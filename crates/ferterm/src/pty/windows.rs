//! The Windows PTY, built on ConPTY (`CreatePseudoConsole`).
//!
//! How a session is put together, all of it private to this file:
//!
//! - Two anonymous pipes carry the child's input and output. Their far ends
//!   belong to the console host, the process Windows runs behind every
//!   pseudoconsole.
//! - The output pipe does not end when the child exits, only when the
//!   pseudoconsole is closed. Each session therefore has a watcher thread that
//!   waits for the child and then closes the pseudoconsole; that is what gives
//!   the reader its end of stream.
//! - Closing a pseudoconsole can block until its pending output has been
//!   consumed. It is only ever done on the watcher thread, never on the
//!   caller's.

use std::env;
use std::ffi::{OsStr, OsString, c_void};
use std::io::{self, Read, Write};
use std::iter;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use ferterm_core::Size;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_BROKEN_PIPE, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    INFINITE, InitializeProcThreadAttributeList, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
    PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW, SetEvent, TerminateProcess,
    UpdateProcThreadAttribute, WaitForMultipleObjects, WaitForSingleObject,
};
use windows_sys::core::HRESULT;

use super::Shell;

/// How long a child gets to exit after its terminal has been closed under it,
/// before it is stopped by force. Windows itself allows a console program five
/// seconds to react to its console closing.
const CLOSE_GRACE: Duration = Duration::from_secs(5);

/// The controlling half of a pseudo-terminal session: writes the child's input,
/// resizes the terminal and, when dropped, ends the session.
///
/// Writing sends bytes to the child as if they had been typed: UTF-8 text and
/// terminal input sequences. A write normally returns at once, but it blocks
/// while the child is not consuming its input and the buffer in between is
/// full. Once the child has exited, writes fail.
///
/// Dropping a `Pty` never blocks. If the child is still running it is told to
/// close, as if its console window had been closed, and is stopped by force if
/// it has not exited a few seconds later. The [`PtyReader`] then reaches its
/// end.
pub struct Pty {
    /// Write end of the pipe the console host reads the child's input from.
    input: Handle,
    session: Arc<Session>,
}

/// The reading half of a pseudo-terminal session: everything the child prints,
/// as the byte stream a terminal emulator parses (UTF-8 text and escape
/// sequences).
///
/// `read` blocks until output is available, so a reader belongs on a thread of
/// its own; it is `Send` for that purpose. `Ok(0)` is returned once the session
/// is over, meaning the child has exited (or the [`Pty`] was dropped) and all
/// remaining output has been read. That is the only notification of the
/// child's exit.
///
/// Output that is not read is not discarded: the child blocks once the buffer in
/// between is full.
pub struct PtyReader {
    /// Read end of the pipe the console host writes the child's output to.
    output: Handle,
}

impl Pty {
    /// Starts `shell` in a new pseudo-terminal of the given size.
    ///
    /// The child inherits this process's environment. A size of zero columns or
    /// rows is treated as one.
    ///
    /// # Errors
    ///
    /// Fails if the terminal cannot be created or the program cannot be
    /// started, for example because it does not exist. `InvalidInput` means
    /// `shell` cannot be expressed as a command: an empty program name, a quote
    /// in it, or a NUL character anywhere.
    pub fn spawn(shell: &Shell, size: Size) -> io::Result<(Pty, PtyReader)> {
        let (input_read, input_write) = pipe()?;
        let (output_read, output_write) = pipe()?;
        let dropped = Handle::event()?;
        let console = PseudoConsole::create(size, &input_read, &output_write)?;
        // The console host now holds its own copies of its pipe ends. Ours have
        // to go, or the output pipe would stay open after the host has exited
        // and the reader would never see the end of the stream.
        drop((input_read, output_write));

        let process = match spawn_process(shell, &console) {
            Ok(process) => process,
            Err(err) => {
                // Closing the console can wait for its output to be consumed, so
                // let go of the output first: then there is nothing to wait for.
                drop(output_read);
                return Err(err);
            }
        };

        let session = Arc::new(Session {
            console: Mutex::new(Some(console)),
            process,
            dropped,
        });
        let watcher = Arc::clone(&session);
        let watching = thread::Builder::new()
            .name("pty-exit-watcher".into())
            .spawn(move || watcher.end_when_child_exits_or_pty_is_dropped());
        if let Err(err) = watching {
            // Without the watcher nothing would ever end this session. Undo the
            // spawn; dropping `session` closes the console on this thread, with
            // the same precaution as above.
            session.process.terminate();
            drop(output_read);
            return Err(err);
        }

        Ok((
            Pty {
                input: input_write,
                session,
            },
            PtyReader {
                output: output_read,
            },
        ))
    }

    /// Tells the child that the terminal now has `size` cells.
    ///
    /// A size of zero columns or rows is treated as one. Does nothing once the
    /// child has exited.
    pub fn resize(&self, size: Size) -> io::Result<()> {
        match self.session.console().as_ref() {
            Some(console) => console.resize(size),
            None => Ok(()),
        }
    }
}

impl Write for Pty {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.input.write(buf)
    }

    /// Does nothing: writes are not buffered on this side.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // Wakes the watcher thread, which closes the console. Nothing here waits
        // for that to happen.
        self.session.dropped.signal();
    }
}

impl Read for PtyReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.output.read(buf)
    }
}

/// What a `Pty` shares with its watcher thread.
struct Session {
    /// `None` once the console has been closed, which ends the session.
    console: Mutex<Option<PseudoConsole>>,
    process: Handle,
    /// An event, signalled when the `Pty` is dropped.
    dropped: Handle,
}

impl Session {
    fn console(&self) -> MutexGuard<'_, Option<PseudoConsole>> {
        // Nothing panics while holding this lock, and the value is valid at every
        // point anyway.
        self.console.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The watcher thread's whole job.
    fn end_when_child_exits_or_pty_is_dropped(&self) {
        wait_for_either(&self.process, &self.dropped);

        // The lock is released before the console is closed: closing may take a
        // while and `resize` must not wait behind it.
        let console = self.console().take();
        drop(console);

        // If the child was still running, closing its console has just told it to
        // exit. Make sure that it does.
        if !self.process.wait(CLOSE_GRACE) {
            self.process.terminate();
        }
    }
}

/// An owned kernel handle, closed when dropped. It may be a pipe end, a process
/// or an event; each method says which it applies to.
struct Handle(HANDLE);

// SAFETY: a kernel handle names a process-wide object and is not tied to the
// thread that opened it, and the calls made on these handles (read, write, wait,
// signal, terminate) may all be made from several threads at once.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Handle {
    /// Creates an event that stays signalled once `signal` has been called.
    fn event() -> io::Result<Self> {
        // SAFETY: null attributes and a null name are allowed; they give an
        // unnamed event that child processes do not inherit.
        let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(event))
    }

    /// Signals an event.
    fn signal(&self) {
        // SAFETY: the handle is a valid event for as long as `self` lives.
        unsafe { SetEvent(self.0) };
    }

    /// Waits for a process to exit or an event to be signalled. Returns whether
    /// that happened within `timeout`.
    fn wait(&self, timeout: Duration) -> bool {
        let millis = u32::try_from(timeout.as_millis()).unwrap_or(INFINITE - 1);
        // SAFETY: the handle is valid for as long as `self` lives.
        unsafe { WaitForSingleObject(self.0, millis) == WAIT_OBJECT_0 }
    }

    /// Stops a process at once. Does nothing if it has already exited.
    fn terminate(&self) {
        // SAFETY: the handle is a valid process for as long as `self` lives.
        unsafe { TerminateProcess(self.0, 1) };
    }

    /// Reads from a pipe, blocking until there is data. `Ok(0)` means the stream
    /// has ended: every write end is closed and everything written was read.
    fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let capacity = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        loop {
            let mut read = 0;
            // SAFETY: `buf` is valid for writes of `capacity` bytes and `read` for
            // one `u32`. The handle is synchronous, so no OVERLAPPED is needed.
            let ok = unsafe {
                ReadFile(
                    self.0,
                    buf.as_mut_ptr(),
                    capacity,
                    &mut read,
                    ptr::null_mut(),
                )
            };
            if ok == 0 {
                let err = io::Error::last_os_error();
                return match err.raw_os_error() {
                    Some(code) if code == ERROR_BROKEN_PIPE as i32 => Ok(0),
                    _ => Err(err),
                };
            }
            // A zero-byte write on the other side completes a read with nothing
            // in it. That is not the end of the stream, so it must not look like it.
            if read > 0 {
                return Ok(read as usize);
            }
        }
    }

    /// Writes to a pipe, blocking while it is full. Returns how much of `buf`
    /// was written.
    fn write(&self, buf: &[u8]) -> io::Result<usize> {
        // Returning early also keeps a zero-byte write out of the pipe, where the
        // other side could mistake it for the end of the stream.
        if buf.is_empty() {
            return Ok(0);
        }
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        let mut written = 0;
        // SAFETY: `buf` is valid for reads of `len` bytes and `written` for writes
        // of one `u32`. The handle is synchronous, so no OVERLAPPED is needed.
        let ok = unsafe { WriteFile(self.0, buf.as_ptr(), len, &mut written, ptr::null_mut()) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(written as usize)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is valid, owned by `self` and not used again.
        unsafe { CloseHandle(self.0) };
    }
}

/// Blocks until one of two processes or events is signalled.
fn wait_for_either(first: &Handle, second: &Handle) {
    let handles = [first.0, second.0];
    // SAFETY: `handles` holds two valid handles and outlives the call.
    unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
}

/// Creates an anonymous pipe and returns its read and write ends. Child
/// processes do not inherit either.
fn pipe() -> io::Result<(Handle, Handle)> {
    let mut read = ptr::null_mut();
    let mut write = ptr::null_mut();
    // SAFETY: both out-pointers are valid for writes. Null attributes make the
    // handles non-inheritable, and a size of zero asks for the default buffer.
    if unsafe { CreatePipe(&mut read, &mut write, ptr::null(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((Handle(read), Handle(write)))
}

/// An open pseudoconsole.
///
/// Dropping it closes the console: programs attached to it are told to exit and
/// the output pipe ends once the console host has written what is pending. On
/// some Windows versions the drop blocks until that output has been consumed.
struct PseudoConsole(HPCON);

impl PseudoConsole {
    /// Creates a pseudoconsole that reads input from `input` and writes output
    /// to `output`. It keeps its own references to both pipe ends.
    fn create(size: Size, input: &Handle, output: &Handle) -> io::Result<Self> {
        let mut console: HPCON = 0;
        // SAFETY: both handles are valid pipe ends and `console` is valid for
        // writes.
        check(unsafe { CreatePseudoConsole(coord(size), input.0, output.0, 0, &mut console) })?;
        Ok(Self(console))
    }

    fn resize(&self, size: Size) -> io::Result<()> {
        // SAFETY: the console is open for as long as `self` lives.
        check(unsafe { ResizePseudoConsole(self.0, coord(size)) })
    }
}

impl Drop for PseudoConsole {
    fn drop(&mut self) {
        // SAFETY: the console is open, owned by `self` and not used again.
        unsafe { ClosePseudoConsole(self.0) };
    }
}

/// Converts a size to the form the console API takes, keeping each dimension
/// within what it accepts.
fn coord(size: Size) -> COORD {
    let cells = |count: u16| count.clamp(1, i16::MAX as u16) as i16;
    COORD {
        X: cells(size.cols),
        Y: cells(size.rows),
    }
}

/// Turns the `HRESULT` of a pseudoconsole call into a `Result`.
fn check(result: HRESULT) -> io::Result<()> {
    if result >= 0 {
        return Ok(());
    }
    // A failure that wraps a Win32 error has the form 0x8007xxxx, with the error
    // code in the low half.
    if (result as u32) >> 16 == 0x8007 {
        return Err(io::Error::from_raw_os_error(result & 0xFFFF));
    }
    Err(io::Error::other(format!(
        "pseudoconsole call failed with HRESULT {result:#010x}"
    )))
}

/// The attribute list that makes `CreateProcessW` attach a child to a
/// pseudoconsole.
struct AttributeList {
    /// Storage for the list, which Windows treats as opaque. `usize` elements
    /// give it pointer alignment.
    storage: Vec<usize>,
}

impl AttributeList {
    fn for_console(console: &PseudoConsole) -> io::Result<Self> {
        let mut bytes = 0;
        // SAFETY: with a null list this call only reports the size needed, through
        // the valid `bytes` pointer. It is documented to fail while doing so.
        unsafe { InitializeProcThreadAttributeList(ptr::null_mut(), 1, 0, &mut bytes) };

        let mut storage = vec![0usize; bytes.div_ceil(size_of::<usize>())];
        // SAFETY: `storage` is at least `bytes` long and suitably aligned.
        if unsafe {
            InitializeProcThreadAttributeList(storage.as_mut_ptr().cast(), 1, 0, &mut bytes)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        // From here on the list is initialised and `Drop` deletes it.
        let mut list = Self { storage };

        // SAFETY: the list is initialised with room for one attribute. For this
        // attribute the value is the console handle itself, not a pointer to it,
        // and the console outlives the list.
        let ok = unsafe {
            UpdateProcThreadAttribute(
                list.as_mut_ptr(),
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                console.0 as *const c_void,
                size_of::<HPCON>(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(list)
    }

    fn as_mut_ptr(&mut self) -> *mut c_void {
        self.storage.as_mut_ptr().cast()
    }
}

impl Drop for AttributeList {
    fn drop(&mut self) {
        // SAFETY: the list was initialised in `for_console` and is not used again.
        unsafe { DeleteProcThreadAttributeList(self.as_mut_ptr()) };
    }
}

/// Starts `shell` attached to `console` and returns the handle of its process.
fn spawn_process(shell: &Shell, console: &PseudoConsole) -> io::Result<Handle> {
    let mut command_line = command_line(shell)?;
    let cwd = shell
        .cwd
        .as_ref()
        .map(|dir| wide(dir.as_os_str()))
        .transpose()?;
    let mut attributes = AttributeList::for_console(console)?;

    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    // Claiming to pass standard handles while passing none stops the child from
    // picking up this process's, which may be redirected to a file or a pipe. It
    // opens the console's instead.
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.lpAttributeList = attributes.as_mut_ptr();

    let mut process = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is either null or points to a live value of the type
    // the API expects: the command line is a mutable NUL-terminated buffer, `cwd`
    // is NUL-terminated, and `startup` really is the extended structure that the
    // creation flag announces. A null environment means "inherit ours", and no
    // handles are inherited.
    let ok = unsafe {
        CreateProcessW(
            ptr::null(),
            command_line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT,
            ptr::null(),
            cwd.as_ref().map_or(ptr::null(), |dir| dir.as_ptr()),
            &startup.StartupInfo,
            &mut process,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // Only the process is of interest; its first thread's handle is closed here.
    drop(Handle(process.hThread));
    Ok(Handle(process.hProcess))
}

impl Shell {
    /// The user's interactive shell, started without arguments in the parent's
    /// working directory.
    ///
    /// On Windows this is PowerShell 7 (`pwsh.exe`) if it is on `PATH`, otherwise
    /// Windows PowerShell (`powershell.exe`) if that is, otherwise the command
    /// interpreter named by `%COMSPEC%`, falling back to `cmd.exe`.
    pub fn platform_default() -> Self {
        let path = env::var_os("PATH").unwrap_or_default();
        Self {
            program: default_program(&path, env::var_os("COMSPEC")),
            args: Vec::new(),
            cwd: None,
        }
    }
}

/// Chooses the default shell from the values of `PATH` and `COMSPEC`.
fn default_program(path: &OsStr, comspec: Option<OsString>) -> OsString {
    ["pwsh.exe", "powershell.exe"]
        .into_iter()
        .find_map(|file| find_on_path(file, path))
        .map(PathBuf::into_os_string)
        .or_else(|| comspec.filter(|program| !program.is_empty()))
        .unwrap_or_else(|| "cmd.exe".into())
}

/// Returns the first `file` found in the directories of `path`, a `PATH`-style
/// list. Relative entries are skipped: they would make the answer depend on the
/// current directory.
fn find_on_path(file: &str, path: &OsStr) -> Option<PathBuf> {
    env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(file))
        .find(|candidate| candidate.is_file())
}

const QUOTE: u16 = b'"' as u16;
const BACKSLASH: u16 = b'\\' as u16;

/// Builds the NUL-terminated command line `CreateProcessW` takes: the program
/// followed by its arguments, quoted so that the child's argument parser gives
/// back exactly `shell.args`.
fn command_line(shell: &Shell) -> io::Result<Vec<u16>> {
    let program: Vec<u16> = shell.program.encode_wide().collect();
    // The program name is parsed without escapes, so a quote in it could not be
    // represented. No file name contains one anyway.
    if program.is_empty() || program.contains(&QUOTE) {
        return Err(invalid_input(
            "the program name is empty or contains a quote",
        ));
    }

    // Always quoted, so a path with spaces is never split at the first one.
    let mut line = vec![QUOTE];
    line.extend(program);
    line.push(QUOTE);
    for arg in &shell.args {
        line.push(b' ' as u16);
        append_quoted(&mut line, arg);
    }
    terminate(line)
}

/// Appends `arg` to a command line in the form the Microsoft C runtime and
/// `CommandLineToArgvW` parse back into the same string.
fn append_quoted(line: &mut Vec<u16>, arg: &OsStr) {
    let arg: Vec<u16> = arg.encode_wide().collect();
    let is_plain = !arg.is_empty()
        && !arg
            .iter()
            .any(|&unit| unit == QUOTE || matches!(unit, 0x20 | 0x09 | 0x0A | 0x0B));
    if is_plain {
        line.extend(arg);
        return;
    }

    // Inside quotes a backslash is literal unless a run of them ends at a quote.
    // Such a run is doubled, and a quote that belongs to the argument gets one
    // more backslash to escape it.
    line.push(QUOTE);
    let mut backslashes = 0;
    for unit in arg {
        if unit == BACKSLASH {
            backslashes += 1;
        } else {
            if unit == QUOTE {
                line.extend(iter::repeat_n(BACKSLASH, backslashes + 1));
            }
            backslashes = 0;
        }
        line.push(unit);
    }
    line.extend(iter::repeat_n(BACKSLASH, backslashes));
    line.push(QUOTE);
}

/// Encodes `text` as a NUL-terminated wide string.
fn wide(text: &OsStr) -> io::Result<Vec<u16>> {
    terminate(text.encode_wide().collect())
}

/// Adds the terminating NUL, refusing strings that already contain one: Windows
/// would silently stop reading at it.
fn terminate(mut text: Vec<u16>) -> io::Result<Vec<u16>> {
    if text.contains(&0) {
        return Err(invalid_input(
            "a NUL character in the program, an argument or the working directory",
        ));
    }
    text.push(0);
    Ok(text)
}

fn invalid_input(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::mpsc::{self, RecvTimeoutError};

    /// Longer than any step of a test should take, even on a busy machine.
    const TIMEOUT: Duration = Duration::from_secs(30);

    fn shell(program: &str, args: &[&str]) -> Shell {
        Shell {
            program: program.into(),
            args: args.iter().map(OsString::from).collect(),
            cwd: None,
        }
    }

    fn spawn(shell: &Shell) -> (Pty, PtyReader) {
        Pty::spawn(shell, Size::new(80, 24)).unwrap()
    }

    /// Runs `step` on another thread and fails the test if it does not finish
    /// within `TIMEOUT`, so that a deadlock is a failed test and not a hung run.
    fn within_timeout<T: Send + 'static>(
        what: &str,
        step: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let (done, result) = mpsc::channel();
        thread::spawn(move || {
            let _ = done.send(step());
        });
        match result.recv_timeout(TIMEOUT) {
            Ok(value) => value,
            Err(RecvTimeoutError::Timeout) => panic!("timed out: {what}"),
            Err(RecvTimeoutError::Disconnected) => panic!("panicked: {what}"),
        }
    }

    /// Everything the child prints until the end of the stream.
    fn read_to_end(mut reader: PtyReader) -> String {
        within_timeout("reading the output to its end", move || {
            let mut output = Vec::new();
            reader.read_to_end(&mut output).unwrap();
            String::from_utf8_lossy(&output).into_owned()
        })
    }

    #[test]
    fn output_ends_once_the_child_has_exited() {
        let (_pty, reader) = spawn(&shell("cmd.exe", &["/c", "echo", "hello"]));
        assert!(read_to_end(reader).contains("hello"));
    }

    #[test]
    fn all_output_arrives_before_the_end() {
        let count = "for /l %i in (1,1,3000) do @echo line%i";
        let (_pty, reader) = spawn(&shell("cmd.exe", &["/c", count]));
        let output = read_to_end(reader);
        assert!(output.contains("line1\r"), "the first line is missing");
        assert!(output.contains("line3000"), "the last line is missing");
    }

    #[test]
    fn written_input_reaches_the_child() {
        let (mut pty, reader) = spawn(&shell("cmd.exe", &[]));
        // `cmd` drops the caret when it runs the command, so the marker without
        // one is the command's output and not the echo of what was typed.
        pty.write_all(b"echo marker^123\r\n").unwrap();
        pty.write_all(b"exit\r\n").unwrap();
        assert!(read_to_end(reader).contains("marker123"));
    }

    #[test]
    fn resize_succeeds_while_running_and_is_ignored_afterwards() {
        let (mut pty, reader) = spawn(&shell("cmd.exe", &[]));
        pty.resize(Size::new(120, 40)).unwrap();
        pty.resize(Size::new(0, 0)).unwrap();
        pty.write_all(b"exit\r\n").unwrap();
        read_to_end(reader);
        pty.resize(Size::new(80, 24)).unwrap();
    }

    #[test]
    fn writes_fail_once_the_child_has_exited() {
        let (mut pty, reader) = spawn(&shell("cmd.exe", &["/c", "echo", "bye"]));
        read_to_end(reader);
        // The console host needs a moment to go away after the output has ended.
        within_timeout("waiting for a write to fail", move || {
            while pty.write(b"x").is_ok() {
                thread::sleep(Duration::from_millis(10));
            }
        });
    }

    #[test]
    fn child_starts_in_the_given_directory() {
        let dir = PathBuf::from(env::var_os("SystemRoot").unwrap());
        let mut shell = shell("cmd.exe", &["/c", "cd"]);
        shell.cwd = Some(dir.clone());
        let (_pty, reader) = spawn(&shell);
        let output = read_to_end(reader).to_lowercase();
        assert!(
            output.contains(&dir.to_str().unwrap().to_lowercase()),
            "{output:?}"
        );
    }

    #[test]
    fn child_inherits_the_environment() {
        // SAFETY: on Windows the environment is changed through a thread-safe
        // system call, and no other test uses this variable.
        unsafe { env::set_var("FERTERM_PTY_TEST", "inherited-value") };
        let (_pty, reader) = spawn(&shell("cmd.exe", &["/c", "echo", "%FERTERM_PTY_TEST%"]));
        assert!(read_to_end(reader).contains("inherited-value"));
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let result = Pty::spawn(
            &shell("ferterm-no-such-program.exe", &[]),
            Size::new(80, 24),
        );
        assert_eq!(result.err().unwrap().kind(), io::ErrorKind::NotFound);
    }

    /// Marks where the arguments under test begin in a re-run of this binary.
    const CHILD_ARGUMENTS: &str = "ferterm-pty-child-arguments";

    /// Not a test of its own: when `arguments_reach_the_child_unchanged` re-runs
    /// this test binary as a PTY child, this prints the arguments it was given.
    #[test]
    fn print_arguments_when_run_as_a_child() {
        let args: Vec<String> = env::args().collect();
        if let Some(marker) = args.iter().position(|arg| arg == CHILD_ARGUMENTS) {
            for arg in &args[marker + 1..] {
                println!("<{arg}>");
            }
        }
    }

    #[test]
    fn arguments_reach_the_child_unchanged() {
        if env::args().any(|arg| arg == CHILD_ARGUMENTS) {
            return;
        }
        let tricky = [
            "two words",
            r#"say "hi" twice"#,
            r"C:\dir with space\",
            "",
            r#"back\\"slash"#,
            "plain",
        ];

        // The test harness takes loose arguments as test filters. With `--exact`
        // only the first one names a test, and the rest are simply carried along.
        let tests = module_path!().split_once("::").unwrap().1;
        let helper = format!("{tests}::print_arguments_when_run_as_a_child");
        let mut args = vec![helper.as_str(), "--exact", "--nocapture", CHILD_ARGUMENTS];
        args.extend(tricky);
        let exe = env::current_exe().unwrap();
        let (_pty, reader) = spawn(&shell(exe.to_str().unwrap(), &args));

        let output = read_to_end(reader);
        for arg in tricky {
            assert!(
                output.contains(&format!("<{arg}>")),
                "{arg:?} is missing from {output:?}"
            );
        }
    }

    /// The command line for `args`, without the program name and the NUL.
    fn quoted(args: &[&str]) -> String {
        let line = command_line(&shell("p", args)).unwrap();
        let line = String::from_utf16(&line[..line.len() - 1]).unwrap();
        line.strip_prefix("\"p\"").unwrap().trim_start().to_owned()
    }

    #[test]
    fn plain_arguments_are_left_alone() {
        assert_eq!(
            quoted(&["/c", "echo", r"C:\dir\file.txt"]),
            r"/c echo C:\dir\file.txt"
        );
    }

    #[test]
    fn arguments_with_whitespace_or_nothing_in_them_are_quoted() {
        assert_eq!(quoted(&["two words"]), r#""two words""#);
        assert_eq!(quoted(&["tab\there"]), "\"tab\there\"");
        assert_eq!(quoted(&["", "x"]), r#""" x"#);
    }

    #[test]
    fn quotes_and_the_backslashes_before_them_are_escaped() {
        assert_eq!(quoted(&[r#"say "hi""#]), r#""say \"hi\"""#);
        assert_eq!(quoted(&[r#"a\"b"#]), r#""a\\\"b""#);
        assert_eq!(quoted(&[r#"a\\"b"#]), r#""a\\\\\"b""#);
    }

    #[test]
    fn trailing_backslashes_are_doubled_only_when_quoted() {
        assert_eq!(quoted(&[r"C:\dir\"]), r"C:\dir\");
        assert_eq!(quoted(&[r"C:\my dir\"]), r#""C:\my dir\\""#);
        assert_eq!(quoted(&[r"a\b c"]), r#""a\b c""#);
    }

    #[test]
    fn the_program_is_always_quoted() {
        let line = command_line(&shell(r"C:\Program Files\x\sh.exe", &["-l"])).unwrap();
        assert_eq!(
            String::from_utf16(&line).unwrap(),
            "\"C:\\Program Files\\x\\sh.exe\" -l\0"
        );
    }

    #[test]
    fn unrepresentable_input_is_rejected() {
        for bad in [
            shell("", &[]),
            shell("a\"b", &[]),
            shell("a\0b", &[]),
            shell("p", &["a\0b"]),
        ] {
            let err = command_line(&bad).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        }
        assert_eq!(
            wide(OsStr::new("a\0b")).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }

    /// A fresh directory holding empty files with the given names.
    fn dir_with(test: &str, files: &[&str]) -> PathBuf {
        let dir = env::temp_dir().join(format!("ferterm-pty-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for file in files {
            fs::write(dir.join(file), b"").unwrap();
        }
        dir
    }

    #[test]
    fn default_shell_prefers_pwsh_then_powershell_then_comspec() {
        let empty = dir_with("empty", &[]);
        let old = dir_with("old", &["powershell.exe"]);
        let both = dir_with("both", &["powershell.exe", "pwsh.exe"]);
        let comspec = || Some(OsString::from(r"C:\custom\cmd.exe"));
        let path = |dirs: &[&PathBuf]| env::join_paths(dirs).unwrap();

        // A later `pwsh.exe` still wins over an earlier `powershell.exe`.
        let chosen = default_program(&path(&[&empty, &old, &both]), comspec());
        assert_eq!(chosen, both.join("pwsh.exe"));

        let chosen = default_program(&path(&[&empty, &old]), comspec());
        assert_eq!(chosen, old.join("powershell.exe"));

        assert_eq!(
            default_program(&path(&[&empty]), comspec()),
            r"C:\custom\cmd.exe"
        );
        assert_eq!(default_program(&path(&[&empty]), None), "cmd.exe");
        assert_eq!(
            default_program(&path(&[&empty]), Some(OsString::new())),
            "cmd.exe"
        );

        for dir in [empty, old, both] {
            fs::remove_dir_all(dir).unwrap();
        }
    }
}
