//! The Windows PTY, built on ConPTY (`CreatePseudoConsole`).
//!
//! How a session is put together, all of it private to this file:
//!
//! - Two anonymous pipes carry the child's input and output. Their far ends
//!   belong to the console host, the process Windows runs behind every
//!   pseudoconsole.
//! - A write to the input pipe blocks while the console host is not reading
//!   it, and the host stops reading while the child's output is not being
//!   consumed. Whoever writes the input may be the one who has to consume the
//!   output, so the input is queued instead, and only a writer thread ever
//!   waits for the pipe.
//! - The output pipe does not end when the child exits, only when the
//!   pseudoconsole has been closed and the console host has gone away. Each
//!   session therefore has a watcher thread that waits for the child and then
//!   closes the pseudoconsole; that is what gives the reader its end of stream.
//! - The console host does not always go away. Closing the pseudoconsole tells
//!   the processes attached to it at that moment to exit, and the host stays
//!   for as long as any process holds on to the console. A process that was
//!   started in the terminal but has yet to attach is not told. If it is the
//!   only one there the host exits anyway and it fails to start. Otherwise it
//!   attaches later and runs on as if nothing had happened, with the pipe open
//!   for as long as it likes. The console cannot be closed a second time, and
//!   nothing tells such a process from one that was started in the terminal to
//!   outlive it, so it is left alone, and the end of the stream is not left to
//!   the pipe. Once the child is gone a reader no longer waits in the pipe: it
//!   looks for output at short intervals, and when it has waited for what was
//!   left of the grace period, it reports the end itself.
//!
//! Dropping a `Pty` whose child is still running has to end the session from
//! this side, which takes three steps. Each of them can wait on the other two,
//! so each runs on a thread of its own and none of them on the caller's:
//!
//! - Closing the pseudoconsole, which tells the child to exit. On some Windows
//!   versions the call does not return until the console host has exited, and
//!   the host does not exit before the child is gone and the output it still
//!   holds has been consumed.
//! - Consuming that output. A child blocked on output nobody reads never learns
//!   that its console was closed. This step is skipped if the reader is already
//!   gone, because then the pipe breaks and nothing can block on it.
//! - Stopping the child by force if it has not exited after a grace period. A
//!   child that was still starting when its console closed can miss the message
//!   altogether.
//!
//! The drop also abandons the queued input. The writer thread may be in the
//! middle of a write to a full pipe at that moment. Nothing interrupts that
//! write and nothing has to: none of the steps above waits for the input pipe,
//! and they are what makes the write return, because the console host either
//! reads again once its output is consumed or goes away.

use std::env;
use std::ffi::{OsStr, OsString, c_void};
use std::io::{self, Read, Write};
use std::iter;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use ferterm_core::Size;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_BROKEN_PIPE, ERROR_OPERATION_ABORTED, HANDLE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
};
use windows_sys::Win32::System::IO::CancelIoEx;
use windows_sys::Win32::System::Pipes::{CreatePipe, PeekNamedPipe};
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateEventW, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, SetEvent, TerminateProcess, UpdateProcThreadAttribute,
    WaitForMultipleObjects, WaitForSingleObject,
};
use windows_sys::core::HRESULT;

use super::Shell;

/// How long a child gets to exit after its terminal has been closed under it,
/// before it is stopped by force. Windows itself allows a console program five
/// seconds to react to its console closing.
const CLOSE_GRACE: Duration = Duration::from_secs(5);

/// The least a reader waits for the console host to end the output once the
/// child is gone, even if the child used up the whole of `CLOSE_GRACE`. The
/// host has to notice that the child is gone and write out what it still
/// holds, and it does that only while somebody reads.
const HOST_GRACE: Duration = Duration::from_millis(500);

/// The exit code given to a child that had to be stopped by force.
const FORCED_EXIT_CODE: u32 = 1;

/// How often a reader looks for output once the child is gone. Until then it
/// waits inside the pipe and the output itself wakes it.
const OUTPUT_POLL: Duration = Duration::from_millis(10);

/// The most input handed to the pipe in one call. A call returns only when the
/// pipe has taken all of it, so this bounds what is still written after the
/// queue has been abandoned.
const WRITE_PIECE: usize = 4096;

/// The controlling half of a pseudo-terminal session: writes the child's input,
/// resizes the terminal and, when dropped, ends the session.
///
/// Writing sends bytes to the child as if they had been typed: UTF-8 text and
/// terminal input sequences. A write never blocks, however much is written and
/// whether or not the child is consuming its input. All of the bytes are
/// accepted at once, and they reach the child in the order they were written.
/// Until the child consumes them they are held in memory, and nothing limits
/// how much that is except how much is written.
///
/// A write never fails either, so it does not tell what becomes of the bytes.
/// Input the child has not consumed when it exits is discarded, and so is
/// input written after that. The way to learn that the child has exited is the
/// end of the [`PtyReader`]. Flushing does nothing: it does not wait for the
/// child.
///
/// Dropping a `Pty` never blocks, whether or not anyone is reading the reader
/// and however much input the child has yet to consume; that input is
/// discarded. If the child is still running it is told to close, as if its
/// console window had been closed, along with anything else it started in the
/// terminal. Should it not exit within a few seconds, it is stopped by force.
/// The reader then reaches its end; output it had not read by the time of the
/// drop may be lost.
///
/// One thing can outlive the session: a program that was only just being
/// started in the terminal when the session ended, by the drop or by the
/// child's own exit. Such a program can miss being told to close and run on,
/// in a terminal nobody sees any more. The reader reaches its end within the
/// same few seconds all the same.
///
/// A `Pty` can be moved to another thread.
pub struct Pty {
    input: Input,
    /// The reader's end of the output pipe, kept so that `drop` can consume
    /// output the reader does not.
    output: Arc<Output>,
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
/// child's exit, and every later read returns `Ok(0)` as well.
///
/// Processes the child leaves running in the terminal do not keep the output
/// open. They are told to close when the child exits, and what they print until
/// they are gone is still read. One that is still there a few seconds later is
/// not waited for: the reader reports the end without it. Only waiting for more
/// output is cut short this way, never output that is waiting to be read,
/// however late the reader gets round to it.
///
/// Output that is not read is not discarded: the child blocks once the buffer in
/// between is full. Dropping the reader does not change that, and does not end
/// the session; dropping the [`Pty`] does.
pub struct PtyReader {
    output: Arc<Output>,
    /// How long this reader has waited for output since the child was gone.
    waited: Duration,
}

impl Pty {
    /// Starts `shell` in a new pseudo-terminal of the given size.
    ///
    /// The child inherits this process's environment, with the variables of
    /// `shell.env` added to it or set anew. A size of zero columns or rows is
    /// treated as one.
    ///
    /// # Errors
    ///
    /// Fails if the terminal cannot be created or the program cannot be
    /// started, for example because it does not exist. `InvalidInput` means
    /// `shell` cannot be expressed as a command: an empty program name, a quote
    /// in it, a NUL character anywhere, or a variable whose name is empty or
    /// has an equals sign in it.
    pub fn spawn(shell: &Shell, size: Size) -> io::Result<(Pty, PtyReader)> {
        let (input_read, input_write) = pipe()?;
        let (output_read, output_write) = pipe()?;
        let dropped = Handle::event()?;
        // Started while there is nothing yet to undo should it fail. If a later
        // step fails instead, dropping `input` is all it takes to end the thread.
        let input = Input::start(input_write)?;
        let console = PseudoConsole::create(size, &input_read, &output_write)?;
        // The console host now holds its own copies of its pipe ends. Ours have
        // to go, or the output pipe would stay open after the host has exited
        // and the reader would never see the end of the stream.
        drop((input_read, output_write));
        let output = Arc::new(Output::new(output_read));

        let process = match spawn_process(shell, &console, 0) {
            Ok(process) => process,
            Err(err) => {
                // Closing the console can wait for its output to be consumed, so
                // let go of the output first: then there is nothing to wait for.
                drop(output);
                return Err(err);
            }
        };

        let session = Arc::new(Session {
            console: Mutex::new(Some(console)),
            process,
            dropped,
            output: Arc::downgrade(&output),
        });
        let watcher = Arc::clone(&session);
        let watching = thread::Builder::new()
            .name("pty-watch".into())
            .spawn(move || watcher.watch());
        if let Err(err) = watching {
            // Without the watcher nothing would ever end this session. Undo the
            // spawn; dropping `session` closes the console on this thread, with
            // the same precaution as above.
            session.process.terminate();
            drop(output);
            return Err(err);
        }

        Ok((
            Pty {
                input,
                output: Arc::clone(&output),
                session,
            },
            PtyReader {
                output,
                waited: Duration::ZERO,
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

    /// The code the child exited with, or `None` while it is running.
    ///
    /// A child that had to be stopped by force, because it did not leave when
    /// its console was closed, has the code 1. One that was closed with its
    /// console has the code of a console program that is interrupted
    /// (0xC000013A).
    pub fn exit_code(&self) -> Option<u32> {
        self.session.process.exit_code()
    }
}

impl Write for Pty {
    /// Accepts all of `buf` and returns at once. The result is always
    /// `Ok(buf.len())`.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.input.push(buf);
        Ok(buf.len())
    }

    /// Does nothing, and always returns `Ok`. In particular it does not wait
    /// for the child to consume what was written.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        // Wakes the watcher thread, which ends the session. Nothing here waits
        // for that to happen.
        self.session.dropped.signal();

        // Whoever holds the reader may not be reading, so the output that is in
        // the way of ending the session is consumed from here, until the stream
        // ends. If the reader is gone there is no need: this is then the last
        // handle to the pipe, and closing it breaks the pipe.
        if Arc::strong_count(&self.output) > 1 {
            let output = Arc::clone(&self.output);
            // Should the thread not start, the session still ends as soon as the
            // reader is read or dropped.
            let _ = thread::Builder::new()
                .name("pty-drain".into())
                .spawn(move || output.discard_until_end());
        }
    }
}

impl Read for PtyReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.output.read(buf, &mut self.waited)
    }
}

/// A session's end of the output pipe, shared by all who read it: the reader,
/// and the thread that consumes the output for a dropped `Pty`.
///
/// While the child runs, a read waits in the pipe for as long as it takes. The
/// pipe does not tell when the output is over, though: the console host can
/// keep it open long after the child is gone (see the top of this file). So
/// from then on a reader waits for output only so long in all, and then takes
/// the output to be over.
struct Output {
    /// Read end of the pipe the console host writes the child's output to.
    pipe: Handle,
    /// Held while the pipe is read or looked into, so that output seen waiting
    /// is still there when it is read. It also tells `child_is_gone` whether a
    /// read is under way.
    reading: Mutex<()>,
    /// Set once the child is gone: how long a reader may spend waiting for
    /// output from then on.
    patience: OnceLock<Duration>,
}

impl Output {
    fn new(pipe: Handle) -> Self {
        Self {
            pipe,
            reading: Mutex::new(()),
            patience: OnceLock::new(),
        }
    }

    /// Reads output, blocking until there is some. `Ok(0)` means the output is
    /// over: the stream has ended, or the child is gone and the caller has
    /// waited for more as long as it may.
    ///
    /// `waited` is how long the caller has waited for output since the child
    /// was gone. Each reader keeps its own count, starting at zero.
    fn read(&self, buf: &mut [u8], waited: &mut Duration) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            match self.read_what_there_is(buf, *waited) {
                Ok(Some(len)) => return Ok(len),
                Ok(None) => {
                    // Measured, because a sleep can take a good deal longer
                    // than it was asked to.
                    let asleep = Instant::now();
                    thread::sleep(OUTPUT_POLL);
                    *waited += asleep.elapsed();
                }
                // `child_is_gone` has interrupted a wait in the pipe. The next
                // attempt does not wait there.
                Err(err) if err.raw_os_error() == Some(ERROR_OPERATION_ABORTED as i32) => {}
                Err(err) => return Err(err),
            }
        }
    }

    /// One attempt at reading. `None` means that there is no output now but
    /// there may be later, which is only ever the answer once the child is
    /// gone. While it runs, this waits for output instead.
    fn read_what_there_is(&self, buf: &mut [u8], waited: Duration) -> io::Result<Option<usize>> {
        let _reading = self.reading.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(&patience) = self.patience.get() else {
            return self.pipe.read(buf).map(Some);
        };
        if waited >= patience {
            return Ok(Some(0));
        }
        match self.pipe.waiting()? {
            // This cannot block: nobody else takes what is waiting.
            Some(1..) => self.pipe.read(buf).map(Some),
            Some(0) => Ok(None),
            None => Ok(Some(0)),
        }
    }

    /// Reads the output to its end and throws it away.
    fn discard_until_end(&self) {
        let mut scratch = [0; 4096];
        let mut waited = Duration::ZERO;
        while matches!(self.read(&mut scratch, &mut waited), Ok(1..)) {}
    }

    /// Tells the readers that the child is gone, and that from now on each of
    /// them is to wait for output no longer than `patience` in all.
    fn child_is_gone(&self, patience: Duration) {
        // Said once per session, so this cannot fail.
        let _ = self.patience.set(patience);
        // A read that began before this may be waiting in the pipe, for output
        // that never comes. Interrupting it once is not enough: a reader that
        // was only about to wait there would not notice. So it is repeated
        // until no read is under way. Every later one finds the patience set.
        while let Err(TryLockError::WouldBlock) = self.reading.try_lock() {
            self.pipe.interrupt_reads();
            thread::sleep(Duration::from_millis(1));
        }
    }
}

/// The child's input on its way to the pipe. Taking bytes never waits for the
/// pipe: they are queued, and a thread of their own writes them out in order.
///
/// Dropping an `Input` abandons what is still queued. The thread then ends by
/// itself, as soon as the write it may be in the middle of returns.
struct Input {
    /// Feeds the writer thread, and has no bound. Each element is what one
    /// `push` was given.
    queue: Sender<Box<[u8]>>,
    /// Tells the writer thread to leave the rest of the queue unwritten.
    abandoned: Arc<AtomicBool>,
}

impl Input {
    /// Starts the thread that writes to `pipe`, the write end of the pipe the
    /// console host reads the child's input from.
    fn start(pipe: Handle) -> io::Result<Self> {
        let (queue, queued) = mpsc::channel();
        let abandoned = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&abandoned);
        thread::Builder::new()
            .name("pty-write".into())
            .spawn(move || write_queued(&pipe, queued, &stop))?;
        Ok(Self { queue, abandoned })
    }

    /// Queues `bytes` to be written after everything queued before.
    fn push(&self, bytes: &[u8]) {
        // Fails once the writer thread has ended because the pipe has failed.
        // The console host is gone then, and with it anyone to write to.
        let _ = self.queue.send(bytes.into());
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        self.abandoned.store(true, Ordering::Release);
    }
}

/// The writer thread's whole job: writes what is queued to `pipe`, in order,
/// until the queue is abandoned or the pipe fails, which it does once the
/// console host has gone away.
///
/// Returning drops `queued`, and whatever is pushed after that is dropped too.
fn write_queued(pipe: &Handle, queued: Receiver<Box<[u8]>>, abandoned: &AtomicBool) {
    // The thread waits here while the queue is empty, and is woken to an end
    // if the `Input` is dropped meanwhile.
    for bytes in queued {
        let mut rest = &bytes[..];
        while !rest.is_empty() {
            if abandoned.load(Ordering::Acquire) {
                return;
            }
            let piece = &rest[..rest.len().min(WRITE_PIECE)];
            match pipe.write(piece) {
                Ok(written @ 1..) => rest = &rest[written..],
                _ => return,
            }
        }
    }
}

/// What a `Pty` shares with the threads that end its session.
struct Session {
    /// `None` once the console has been closed, which ends the session.
    console: Mutex<Option<PseudoConsole>>,
    process: Handle,
    /// An event, signalled when the `Pty` is dropped.
    dropped: Handle,
    /// The output, unless nobody is left to read it. Keeping it here for good
    /// would keep the pipe open, and a child blocked on output could then not
    /// be told to close.
    output: Weak<Output>,
}

impl Session {
    fn console(&self) -> MutexGuard<'_, Option<PseudoConsole>> {
        // Nothing panics while holding this lock, and the value is valid at every
        // point anyway.
        self.console.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Closes the console unless that has been done already. This can block
    /// until the child is gone and its remaining output has been consumed.
    fn close_console(&self) {
        // The lock is released before the console is closed, so that `resize`
        // never waits behind a slow close.
        let console = self.console().take();
        drop(console);
    }

    /// The watcher thread's whole job: ends the session when the child exits or
    /// the `Pty` is dropped, whichever happens first.
    fn watch(self: &Arc<Self>) {
        wait_for_either(&self.process, &self.dropped);

        // Whatever is in the terminal has the grace period to go away, counted
        // from the closing of the console. If the child has exited by itself,
        // that is now.
        let mut left = CLOSE_GRACE;
        if !self.process.has_exited() {
            // The `Pty` was dropped under a running child. Closing the console
            // tells the child to exit, but it happens on another thread: this one
            // has to stay free to stop a child that does not react.
            let closed = Instant::now();
            let closer = Arc::clone(self);
            let closing = thread::Builder::new()
                .name("pty-close".into())
                .spawn(move || closer.close_console());
            // If that thread did not start, the console is closed below instead,
            // where the call may not return while the child lives. The child then
            // cannot be given time to exit by itself.
            if closing.is_err() || !self.process.wait(CLOSE_GRACE) {
                self.process.terminate();
            }
            left = CLOSE_GRACE.saturating_sub(closed.elapsed()).max(HOST_GRACE);
        }

        // The child is gone. The console host should follow, and end the output
        // by that, but it can stay. Whoever reads the output is told not to wait
        // for it beyond what is left of the time.
        if let Some(output) = self.output.upgrade() {
            output.child_is_gone(left);
        }

        // If the console is still open, closing it is what makes the host go;
        // nothing else depends on this thread, so it may block.
        self.close_console();
    }
}

/// An owned kernel handle, closed when dropped. It may be a pipe end, a process
/// or an event; each method says which it applies to.
struct Handle(HANDLE);

// SAFETY: a kernel handle names a process-wide object and is not tied to the
// thread that opened it, and the calls made on these handles (read, write,
// interrupt, wait, signal, terminate) may all be made from several threads at
// once.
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

    /// Whether a process has exited.
    fn has_exited(&self) -> bool {
        self.wait(Duration::ZERO)
    }

    /// The code a process exited with, or `None` while it is running.
    fn exit_code(&self) -> Option<u32> {
        // A process that has not exited has the code of `STILL_ACTIVE`, which
        // one that has can have as well. Looking at the handle first tells the
        // two apart.
        if !self.has_exited() {
            return None;
        }
        let mut code = 0;
        // SAFETY: the handle is a valid process for as long as `self` lives,
        // and `code` is valid for writes.
        let ok = unsafe { GetExitCodeProcess(self.0, &mut code) };
        (ok != 0).then_some(code)
    }

    /// Stops a process at once. Does nothing if it has already exited.
    fn terminate(&self) {
        // SAFETY: the handle is a valid process for as long as `self` lives.
        unsafe { TerminateProcess(self.0, FORCED_EXIT_CODE) };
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

    /// How many bytes are waiting in a pipe to be read. `None` means the stream
    /// has ended: every write end is closed and everything written was read.
    fn waiting(&self) -> io::Result<Option<usize>> {
        let mut waiting = 0;
        // SAFETY: only the count is asked for, through a pointer valid for
        // writes of one `u32`. The other out-pointers may be null.
        let ok = unsafe {
            PeekNamedPipe(
                self.0,
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                &mut waiting,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            let err = io::Error::last_os_error();
            return match err.raw_os_error() {
                Some(code) if code == ERROR_BROKEN_PIPE as i32 => Ok(None),
                _ => Err(err),
            };
        }
        Ok(Some(waiting as usize))
    }

    /// Makes the reads that are waiting in a pipe for data fail with
    /// `ERROR_OPERATION_ABORTED`, whichever threads they are on. A read that
    /// begins after this is not affected.
    fn interrupt_reads(&self) {
        // SAFETY: the handle is valid for as long as `self` lives. A null
        // OVERLAPPED selects every operation pending on it.
        unsafe { CancelIoEx(self.0, ptr::null()) };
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
        // Tests can ask for a close that blocks the way it does on older versions
        // of Windows, whatever this one does.
        #[cfg(test)]
        let host = tests::host_to_wait_for(self.0);
        // SAFETY: the console is open, owned by `self` and not used again.
        unsafe { ClosePseudoConsole(self.0) };
        #[cfg(test)]
        if let Some(host) = host {
            host.wait(Duration::MAX);
        }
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
/// `flags` are creation flags on top of those this takes care of; a session's
/// child has none.
fn spawn_process(
    shell: &Shell,
    console: &PseudoConsole,
    flags: PROCESS_CREATION_FLAGS,
) -> io::Result<Handle> {
    let mut command_line = command_line(shell)?;
    let cwd = shell
        .cwd
        .as_ref()
        .map(|dir| wide(dir.as_os_str()))
        .transpose()?;
    let environment = environment_block(shell)?;
    let mut attributes = AttributeList::for_console(console)?;

    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    // Claiming to pass standard handles while passing none stops the child from
    // picking up this process's, which may be redirected to a file or a pipe. It
    // opens the console's instead.
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.lpAttributeList = attributes.as_mut_ptr();

    let mut process = PROCESS_INFORMATION::default();
    let (block, unicode): (*const c_void, _) = match &environment {
        Some(block) => (block.as_ptr().cast(), CREATE_UNICODE_ENVIRONMENT),
        None => (ptr::null(), 0),
    };
    // SAFETY: every pointer is either null or points to a live value of the type
    // the API expects: the command line is a mutable NUL-terminated buffer, `cwd`
    // is NUL-terminated, the environment is a block of wide strings that ends in
    // two NULs, as the creation flag announces, or null, which means "inherit
    // ours", and the startup information is the whole extended structure, as its
    // creation flag announces. No handles are inherited.
    let ok = unsafe {
        CreateProcessW(
            ptr::null(),
            command_line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT | unicode | flags,
            block,
            cwd.as_ref().map_or(ptr::null(), |dir| dir.as_ptr()),
            ptr::from_ref(&startup).cast(),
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
            env: Vec::new(),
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
    nul_terminated(line)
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
    nul_terminated(text.encode_wide().collect())
}

/// Adds the terminating NUL, refusing strings that already contain one: Windows
/// would silently stop reading at it.
fn nul_terminated(mut text: Vec<u16>) -> io::Result<Vec<u16>> {
    if text.contains(&0) {
        return Err(invalid_input(
            "a NUL character in the program, an argument, the working directory or a variable",
        ));
    }
    text.push(0);
    Ok(text)
}

/// The environment the child is given: `None` where it is to have this
/// process's as it is, which is where `shell` adds nothing to it.
fn environment_block(shell: &Shell) -> io::Result<Option<Vec<u16>>> {
    if shell.env.is_empty() {
        return Ok(None);
    }
    environment_of(env::vars_os(), &shell.env).map(Some)
}

/// The block of wide strings that `CreateProcessW` takes as an environment,
/// of the variables `inherited` plus those of `added`, one of which takes
/// the place of an inherited variable of the same name.
///
/// Each variable is `NAME=value` and ends in a NUL, and the block in one
/// more. The strings are in the order of their names without regard to case,
/// as the documentation of `CreateProcessW` asks for: programs that look
/// through the block by name rely on it.
fn environment_of(
    inherited: impl Iterator<Item = (OsString, OsString)>,
    added: &[(OsString, OsString)],
) -> io::Result<Vec<u16>> {
    let mut variables: Vec<(Vec<u16>, Vec<u16>)> = Vec::new();
    for (name, value) in added {
        let name: Vec<u16> = name.encode_wide().collect();
        // A name with an equals sign in it would be read as a shorter name
        // and a value; the names of the hidden variables that start with
        // one are the system's.
        if name.is_empty() || name.contains(&EQUALS) {
            return Err(invalid_input(
                "the name of an environment variable is empty or has an equals sign in it",
            ));
        }
        variables.push((name, value.encode_wide().collect()));
    }
    let named = |variables: &[(Vec<u16>, Vec<u16>)], name: &[u16]| {
        variables
            .iter()
            .any(|(other, _)| compare_names(other, name).is_eq())
    };
    let own = variables.len();
    for (name, value) in inherited {
        let name: Vec<u16> = name.encode_wide().collect();
        if !named(&variables[..own], &name) {
            variables.push((name, value.encode_wide().collect()));
        }
    }
    variables.sort_by(|(one, _), (other, _)| compare_names(one, other));

    let mut block = Vec::new();
    for (name, value) in variables {
        let mut entry = name;
        entry.push(EQUALS);
        entry.extend(value);
        block.extend(nul_terminated(entry)?);
    }
    // An empty environment is two NULs, not one.
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

const EQUALS: u16 = b'=' as u16;

/// How the names of two variables are ordered, and when they are the same
/// name: by their upper-case letters, a code unit at a time.
fn compare_names(one: &[u16], other: &[u16]) -> std::cmp::Ordering {
    let upper = |unit: &u16| {
        char::from_u32(u32::from(*unit)).map_or(*unit, |letter| {
            let mut upper = letter.to_uppercase();
            match (upper.next(), upper.next()) {
                (Some(only), None) if u32::from(only) <= u32::from(u16::MAX) => only as u16,
                _ => *unit,
            }
        })
    };
    one.iter().map(upper).cmp(other.iter().map(upper))
}

fn invalid_input(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::windows::io::AsRawHandle;
    use std::process;
    use std::sync::Weak;
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::Instant;

    use windows_sys::Win32::Foundation::{
        DUPLICATE_SAME_ACCESS, DuplicateHandle, STATUS_CONTROL_C_EXIT,
    };
    use windows_sys::Win32::System::Console::{
        CONSOLE_SCREEN_BUFFER_INFO, FreeConsole, GetConsoleScreenBufferInfo, GetStdHandle,
        STD_OUTPUT_HANDLE, SetConsoleMode,
    };
    use windows_sys::Win32::System::Pipes::GetNamedPipeInfo;
    use windows_sys::Win32::System::Threading::{
        CREATE_SUSPENDED, GetCurrentProcess, GetExitCodeProcess, GetProcessId,
    };

    /// Longer than any step of a test should take, even on a busy machine.
    const TIMEOUT: Duration = Duration::from_secs(30);

    fn shell(program: &str, args: &[&str]) -> Shell {
        Shell {
            program: program.into(),
            args: args.iter().map(OsString::from).collect(),
            cwd: None,
            env: Vec::new(),
        }
    }

    fn spawn(shell: &Shell) -> (Pty, PtyReader) {
        spawn_closing(Close::Native, shell)
    }

    /// How closing the console behaves in a test session.
    #[derive(Clone, Copy, Debug)]
    enum Close {
        /// The way this version of Windows does it.
        Native,
        /// Not returning until the console host has exited, the way older
        /// versions of Windows do it. Emulated where the system does not.
        Blocking,
    }

    /// Runs `test` once for each way of closing the console.
    fn with_each_close(test: impl Fn(Close)) {
        for close in [Close::Native, Close::Blocking] {
            // Shown only if the test fails.
            println!("with a {close:?} close:");
            test(close);
        }
    }

    /// Runs `test` for each way of closing the console, both at the same time.
    /// For tests that spend seconds waiting.
    fn with_each_close_at_once(test: impl Fn(Close) + Sync) {
        let test = &test;
        thread::scope(|scope| {
            for close in [Close::Native, Close::Blocking] {
                // The name is part of what a failure prints.
                thread::Builder::new()
                    .name(format!("with a {close:?} close"))
                    .spawn_scoped(scope, move || test(close))
                    .unwrap();
            }
        });
    }

    /// The open consoles whose close has to block.
    static BLOCKING_CLOSES: Mutex<Vec<HPCON>> = Mutex::new(Vec::new());

    fn spawn_closing(close: Close, shell: &Shell) -> (Pty, PtyReader) {
        let (pty, reader) = Pty::spawn(shell, Size::new(80, 24)).unwrap();
        if let Close::Blocking = close {
            // While this lock is held the watcher cannot close the console, so
            // the console is either listed in time or closed already.
            if let Some(console) = pty.session.console().as_ref() {
                assert!(
                    console_host(console.0).is_some(),
                    "the console host cannot be found, so a blocking close cannot be emulated"
                );
                BLOCKING_CLOSES.lock().unwrap().push(console.0);
            }
        }
        (pty, reader)
    }

    /// Called just before a console is closed. Returns the console host process
    /// if the close has to wait for it to exit.
    pub(super) fn host_to_wait_for(console: HPCON) -> Option<Handle> {
        let mut blocking = BLOCKING_CLOSES.lock().unwrap();
        let listed = blocking.iter().position(|&listed| listed == console)?;
        blocking.swap_remove(listed);
        console_host(console)
    }

    /// The console host process behind an open pseudoconsole.
    fn console_host(console: HPCON) -> Option<Handle> {
        // SAFETY: this relies on something Windows does not document, though it
        // has not changed since pseudoconsoles were introduced and is public in
        // Microsoft's terminal sources: the value points to three handles, the
        // third being the console host process. The handle is only duplicated,
        // and the copy is checked to be a process.
        unsafe {
            let host = *(console as *const HANDLE).add(2);
            let this = GetCurrentProcess();
            let mut copy = ptr::null_mut();
            if DuplicateHandle(this, host, this, &mut copy, 0, 0, DUPLICATE_SAME_ACCESS) == 0 {
                return None;
            }
            let copy = Handle(copy);
            (GetProcessId(copy.0) != 0).then_some(copy)
        }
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
        with_each_close(|close| {
            let (_pty, reader) = spawn_closing(close, &shell("cmd.exe", &["/c", "echo", "hello"]));
            assert!(read_to_end(reader).contains("hello"));
        });
    }

    #[test]
    fn all_output_arrives_before_the_end() {
        with_each_close(|close| {
            // Far more than the buffers on the way hold, from a child that
            // exits the moment it has printed it. It is printed in one go: a
            // line at a time is a round trip to the console host each, and on
            // a busy machine three thousand of those take longer than a test
            // may.
            let helper = "print_lines_when_run_as_a_child";
            let (_pty, reader) = spawn_closing(close, &this_binary_running(helper, &["3000"]));
            let output = read_to_end(reader);
            assert!(output.contains("line1\r"), "the first line is missing");
            assert!(output.contains("line3000"), "the last line is missing");
        });
    }

    #[test]
    fn output_ends_even_if_the_child_leaves_a_process_behind() {
        with_each_close(|close| {
            // `ping` keeps running in the terminal long after `cmd` has exited,
            // and for longer than this test waits.
            let leave_behind = ["/c", "start", "/b", "ping", "-n", "100", "127.0.0.1"];
            let (_pty, reader) = spawn_closing(close, &shell("cmd.exe", &leave_behind));
            read_to_end(reader);
        });
    }

    /// A process in a session's terminal that has yet to attach to the console
    /// and never will: it is suspended before it has run at all. To the console
    /// host it is a program that is still starting. Dropping this stops it.
    struct Unattached(Handle);

    impl Unattached {
        fn start_in(pty: &Pty) -> Self {
            let console = pty.session.console();
            let console = console.as_ref().expect("the console has been closed");
            Self(spawn_process(&shell("cmd.exe", &[]), console, CREATE_SUSPENDED).unwrap())
        }
    }

    impl Drop for Unattached {
        fn drop(&mut self) {
            self.0.terminate();
        }
    }

    #[test]
    fn output_ends_even_if_a_process_left_behind_has_yet_to_attach() {
        with_each_close_at_once(|close| {
            let (mut pty, reader) = spawn_closing(close, &shell("cmd.exe", &[]));
            // One process that is running in the terminal when the child exits
            // and is told to close with the console. Every reply `ping` prints
            // has its time to live in it, whatever the system language.
            pty.write_all(b"start \"\" /b ping -n 100 127.0.0.1\r\n")
                .unwrap();
            let reader = read_until(reader, "TTL=");
            // And one that is not told, which keeps the console host.
            let _unattached = Unattached::start_in(&pty);
            pty.write_all(b"exit\r\n").unwrap();
            read_to_end(reader);
        });
    }

    #[test]
    fn reads_after_the_end_keep_reporting_it() {
        let (_pty, mut reader) = spawn(&shell("cmd.exe", &["/c", "echo", "hello"]));
        let after_the_end = within_timeout("reading past the end", move || {
            reader.read_to_end(&mut Vec::new()).unwrap();
            reader.read(&mut [0; 16]).unwrap()
        });
        assert_eq!(after_the_end, 0);
    }

    #[test]
    fn written_input_reaches_the_child() {
        with_each_close(|close| {
            let (mut pty, reader) = spawn_closing(close, &shell("cmd.exe", &[]));
            // `cmd` drops the caret when it runs the command, so the marker
            // without one is the command's output and not the echo of what was
            // typed.
            pty.write_all(b"echo marker^123\r\n").unwrap();
            pty.write_all(b"exit\r\n").unwrap();
            assert!(read_to_end(reader).contains("marker123"));
        });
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
    fn a_resize_reaches_the_child() {
        let helper = "report_the_console_size_when_run_as_a_child";
        let (pty, reader) = spawn(&this_binary_running(helper, &["97", "43"]));
        pty.resize(Size::new(97, 43)).unwrap();
        assert!(read_to_end(reader).contains("<resized>"));
    }

    /// Reads output until `text` shows up in it, which proves the child has got
    /// that far.
    fn read_until(mut reader: PtyReader, text: &'static str) -> PtyReader {
        within_timeout("waiting for output", move || {
            let mut output = Vec::new();
            let mut buf = [0; 1024];
            while !String::from_utf8_lossy(&output).contains(text) {
                let len = reader.read(&mut buf).unwrap();
                assert!(len > 0, "the output ended before {text:?} appeared");
                output.extend_from_slice(&buf[..len]);
            }
            reader
        })
    }

    /// Starts an interactive `cmd` and waits until it is taking input.
    fn spawn_idle(close: Close) -> (Pty, PtyReader) {
        let (mut pty, reader) = spawn_closing(close, &shell("cmd.exe", &[]));
        pty.write_all(b"echo rea^dy\r\n").unwrap();
        (pty, read_until(reader, "ready"))
    }

    /// Starts a child that prints without end and waits until it has begun.
    /// Unless its output is read it soon blocks, with every buffer on the way
    /// full.
    fn spawn_flood(close: Close) -> (Pty, PtyReader) {
        let forever = "for /l %i in () do @echo flooding the terminal";
        let (pty, reader) = spawn_closing(close, &shell("cmd.exe", &["/c", forever]));
        (pty, read_until(reader, "flooding"))
    }

    /// How many bytes a pipe takes in before a write to it has to wait, as seen
    /// from its read end.
    fn capacity(pipe: &Handle) -> usize {
        let mut capacity = 0;
        // SAFETY: the handle is a pipe and the size asked for goes through a
        // pointer valid for writes. The other out-pointers may be null.
        let ok = unsafe {
            GetNamedPipeInfo(
                pipe.0,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut capacity,
                ptr::null_mut(),
            )
        };
        assert_ne!(ok, 0, "{}", io::Error::last_os_error());
        capacity as usize
    }

    /// Waits until a write to `pipe` is stuck: more is waiting to be read than
    /// the pipe holds, and the rest of it is a write that cannot finish until
    /// somebody reads. Nobody may be reading the pipe meanwhile.
    fn wait_for_a_write_to_get_stuck(pipe: &Handle) {
        let holds = capacity(pipe);
        assert!(holds > 0, "the pipe does not say how much it holds");
        let deadline = Instant::now() + TIMEOUT;
        while pipe.waiting().unwrap().expect("the stream ended") <= holds {
            assert!(Instant::now() < deadline, "timed out: no write got stuck");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until the output of a flooding child has piled up: the console
    /// host is stuck writing it to a pipe that nobody reads, and the child,
    /// which goes on printing, is stuck behind the host.
    fn let_output_pile_up(pty: &Pty) {
        wait_for_a_write_to_get_stuck(&pty.output.pipe);
    }

    /// The exit code of a console program that was ended by closing its console,
    /// as opposed to `FORCED_EXIT_CODE`.
    const CLOSED_WITH_CONSOLE: u32 = STATUS_CONTROL_C_EXIT as u32;

    /// Drops `pty`, whose child is running. The drop must return promptly and
    /// the child must go away. Returns the child's exit code.
    fn drop_and_wait_for_the_child(pty: Pty) -> u32 {
        let session = Arc::clone(&pty.session);
        assert!(
            !session.process.has_exited(),
            "the child exited before the drop"
        );

        let elapsed = within_timeout("dropping the Pty", move || {
            let start = Instant::now();
            drop(pty);
            start.elapsed()
        });
        assert!(
            elapsed < Duration::from_secs(2),
            "the drop took {elapsed:?}"
        );

        within_timeout("waiting for the child", move || {
            assert!(
                session.process.wait(TIMEOUT / 2),
                "the child is still running"
            );
            let mut code = 0;
            // SAFETY: the handle is a valid process and `code` is valid for writes.
            assert_ne!(
                unsafe { GetExitCodeProcess(session.process.0, &mut code) },
                0
            );
            code
        })
    }

    #[test]
    fn dropping_the_pty_closes_an_idle_child_and_ends_its_output() {
        with_each_close(|close| {
            let (pty, reader) = spawn_idle(close);
            assert_eq!(drop_and_wait_for_the_child(pty), CLOSED_WITH_CONSOLE);
            read_to_end(reader);
        });
    }

    #[test]
    fn dropping_the_pty_closes_a_child_whose_output_is_being_read() {
        with_each_close(|close| {
            let (pty, reader) = spawn_flood(close);
            let (done, output) = mpsc::channel();
            thread::spawn(move || done.send(read_to_end(reader)));
            assert_eq!(drop_and_wait_for_the_child(pty), CLOSED_WITH_CONSOLE);
            output
                .recv_timeout(TIMEOUT)
                .expect("the output did not end");
        });
    }

    #[test]
    fn dropping_the_pty_closes_a_child_blocked_on_output_nobody_reads() {
        with_each_close(|close| {
            let (pty, reader) = spawn_flood(close);
            let_output_pile_up(&pty);
            // A child that could not be told to close would be stopped by force
            // and exit with a different code.
            assert_eq!(drop_and_wait_for_the_child(pty), CLOSED_WITH_CONSOLE);
            // The reader was there all along without reading. All that is left
            // for it is the end of the stream.
            read_to_end(reader);
        });
    }

    #[test]
    fn dropping_the_pty_closes_a_child_whose_reader_is_gone() {
        with_each_close(|close| {
            let (pty, reader) = spawn_flood(close);
            let_output_pile_up(&pty);
            drop(reader);
            assert_eq!(drop_and_wait_for_the_child(pty), CLOSED_WITH_CONSOLE);
        });
    }

    #[test]
    fn dropping_the_pty_right_after_spawning_ends_the_child() {
        // A child that is still starting may be closed with its console, fail to
        // start without one, or miss the close and be stopped by force. Whichever
        // it is, it must not survive.
        with_each_close(|close| {
            for _ in 0..3 {
                let (pty, reader) = spawn_closing(close, &shell("cmd.exe", &[]));
                drop_and_wait_for_the_child(pty);
                read_to_end(reader);
            }
        });
    }

    #[test]
    fn dropping_the_pty_ends_the_output_though_a_process_has_yet_to_attach() {
        with_each_close_at_once(|close| {
            let (pty, reader) = spawn_idle(close);
            // The close reaches the child and not this one, which keeps the
            // console host.
            let _unattached = Unattached::start_in(&pty);
            assert_eq!(drop_and_wait_for_the_child(pty), CLOSED_WITH_CONSOLE);
            read_to_end(reader);
        });
    }

    #[test]
    fn dropping_the_pty_stops_a_child_that_does_not_react_by_force() {
        let detached = env::temp_dir().join(format!("ferterm-pty-{}-detached", process::id()));
        let _ = fs::remove_file(&detached);
        let helper = "detach_from_the_console_when_run_as_a_child";
        let (pty, _reader) = spawn(&this_binary_running(helper, &[detached.to_str().unwrap()]));

        let appeared = detached.clone();
        within_timeout("waiting for the child to detach", move || {
            while !appeared.exists() {
                thread::sleep(Duration::from_millis(10));
            }
        });
        assert_eq!(drop_and_wait_for_the_child(pty), FORCED_EXIT_CODE);
        fs::remove_file(detached).unwrap();
    }

    /// Far more input than fits in the buffers between a `Pty` and its child.
    const LARGE_INPUT: usize = 4 * 1024 * 1024;

    /// Writes `input` to the child, `piece` bytes at a time. None of it may
    /// wait for the child to take it: in the tests that use this the child
    /// would not, or not before its output is read.
    fn write_without_waiting(mut pty: Pty, input: Vec<u8>, piece: usize) -> Pty {
        let (pty, elapsed) = within_timeout("writing input", move || {
            let start = Instant::now();
            for piece in input.chunks(piece) {
                pty.write_all(piece).unwrap();
            }
            pty.flush().unwrap();
            (pty, start.elapsed())
        });
        assert!(
            elapsed < Duration::from_secs(1),
            "the write took {elapsed:?}"
        );
        pty
    }

    #[test]
    fn a_large_write_returns_at_once_though_the_child_takes_no_input() {
        // A child blocked on output that nobody reads takes no input, and
        // neither does the console host on its behalf.
        let (pty, reader) = spawn_flood(Close::Native);
        let_output_pile_up(&pty);
        let pty = write_without_waiting(pty, vec![b'x'; LARGE_INPUT], LARGE_INPUT);
        drop(pty);
        read_to_end(reader);
    }

    /// Text in which no stretch looks like another: the numbers from zero up.
    /// A part of it that is lost, repeated or out of place shows.
    fn counting() -> impl Iterator<Item = u8> {
        (0u32..).flat_map(|number| format!("{number} ").into_bytes())
    }

    /// How much input the echoing child is sent. Its echo alone is far more
    /// than the buffers on the way back hold.
    const ECHOED_INPUT: usize = 256 * 1024;

    #[test]
    fn input_written_in_pieces_arrives_complete_and_in_order() {
        let helper = "echo_the_input_when_run_as_a_child";
        let (pty, reader) = spawn(&this_binary_running(helper, &[]));
        let mut input: Vec<u8> = counting().take(ECHOED_INPUT).collect();
        input.push(b'\r');
        // All of it is written before any of the echo is read, the way a paste
        // is.
        let _pty = write_without_waiting(pty, input, 1000);

        let output = read_to_end(reader);
        let verdict = output.rfind('<').map_or("", |start| &output[start..]);
        assert!(
            verdict.starts_with(&format!("<{ECHOED_INPUT} bytes in order>")),
            "{verdict:?}"
        );
    }

    #[test]
    fn writes_are_accepted_and_discarded_once_the_child_has_exited() {
        let (mut pty, reader) = spawn(&shell("cmd.exe", &["/c", "echo", "bye"]));
        read_to_end(reader);
        within_timeout("writing to a child that has exited", move || {
            // The console host needs a moment to go away after the output has
            // ended. The next write finds the pipe broken, which ends the
            // writer thread: it holds a share of the flag while it runs.
            while Arc::strong_count(&pty.input.abandoned) > 1 {
                assert_eq!(pty.write(b"x").unwrap(), 1);
                thread::sleep(Duration::from_millis(10));
            }
            // From here on there is no one left to keep what is written.
            pty.write_all(&vec![b'x'; LARGE_INPUT]).unwrap();
            pty.flush().unwrap();
        });
    }

    /// Starts a child that takes no input, writes it a large one and waits
    /// until the writer thread is stuck with it. Also returns what tells
    /// whether that thread has ended: it holds a share of the flag while it
    /// runs.
    fn spawn_with_input_stuck(close: Close) -> (Pty, PtyReader, Weak<AtomicBool>) {
        let (pty, reader) = spawn_flood(close);
        let_output_pile_up(&pty);
        let pty = write_without_waiting(pty, vec![b'x'; LARGE_INPUT], LARGE_INPUT);
        // The far end of the input pipe is the console host's, so there is no
        // looking into it. Should this not be long enough for the writer
        // thread to get stuck, the tests that follow prove less, but pass.
        thread::sleep(Duration::from_millis(100));
        let writer = Arc::downgrade(&pty.input.abandoned);
        (pty, reader, writer)
    }

    /// Waits for the writer thread of a `Pty` that has been dropped to end.
    fn wait_for_the_writer_to_end(writer: Weak<AtomicBool>) {
        within_timeout("waiting for the writer thread to end", move || {
            while writer.strong_count() > 0 {
                thread::sleep(Duration::from_millis(10));
            }
        });
    }

    #[test]
    fn dropping_the_pty_closes_a_child_that_has_input_queued() {
        with_each_close(|close| {
            let (pty, reader, writer) = spawn_with_input_stuck(close);
            let dropped = Instant::now();
            // A child that could not be told to close would be stopped by force
            // and exit with a different code.
            assert_eq!(drop_and_wait_for_the_child(pty), CLOSED_WITH_CONSOLE);
            read_to_end(reader);
            // The queued input must not hold up the end of the session.
            let elapsed = dropped.elapsed();
            assert!(
                elapsed < CLOSE_GRACE,
                "the output ended {elapsed:?} after the drop"
            );
            wait_for_the_writer_to_end(writer);
        });
    }

    #[test]
    fn dropping_the_pty_closes_a_child_that_has_input_queued_and_no_reader() {
        with_each_close(|close| {
            let (pty, reader, writer) = spawn_with_input_stuck(close);
            drop(reader);
            assert_eq!(drop_and_wait_for_the_child(pty), CLOSED_WITH_CONSOLE);
            wait_for_the_writer_to_end(writer);
        });
    }

    /// A large input queued for a pipe that nobody reads, and the read end of
    /// that pipe. The writer thread is stuck in a write by the time this
    /// returns.
    fn input_stuck_in_a_pipe() -> (Input, Handle) {
        let (read, write) = pipe().unwrap();
        let input = within_timeout("queueing input", move || {
            let input = Input::start(write).unwrap();
            input.push(&vec![b'x'; LARGE_INPUT]);
            input
        });
        wait_for_a_write_to_get_stuck(&read);
        (input, read)
    }

    #[test]
    fn abandoned_input_is_left_unwritten() {
        let (input, pipe) = input_stuck_in_a_pipe();
        drop(input);
        // The stream ends when the writer thread has ended and let go of its
        // end of the pipe.
        let written = within_timeout("reading the pipe to its end", move || {
            let mut written = 0;
            let mut buf = [0; 4096];
            loop {
                match pipe.read(&mut buf).unwrap() {
                    0 => break written,
                    len => written += len,
                }
            }
        });
        // What the pipe was holding still arrives, and so does the piece that
        // was waiting for room in it: a few kilobytes. The rest must not.
        assert!(written < LARGE_INPUT / 100, "{written} bytes were written");
    }

    #[test]
    fn the_writer_thread_ends_when_its_pipe_breaks() {
        let (input, pipe) = input_stuck_in_a_pipe();
        drop(pipe);
        within_timeout("waiting for the writer thread to end", move || {
            // It holds a share of the flag while it runs.
            while Arc::strong_count(&input.abandoned) > 1 {
                thread::sleep(Duration::from_millis(10));
            }
        });
    }

    #[test]
    fn the_bytes_waiting_in_a_pipe_are_counted_until_the_stream_has_ended() {
        let (read, write) = pipe().unwrap();
        assert_eq!(read.waiting().unwrap(), Some(0));
        write.write(b"abc").unwrap();
        assert_eq!(read.waiting().unwrap(), Some(3));
        // The stream has not ended while there is something left to read.
        drop(write);
        assert_eq!(read.waiting().unwrap(), Some(3));
        assert_eq!(read.read(&mut [0; 8]).unwrap(), 3);
        assert_eq!(read.waiting().unwrap(), None);
    }

    /// An output with nothing but a pipe behind it, and the pipe's write end.
    fn output_of_a_pipe() -> (Arc<Output>, Handle) {
        let (read, write) = pipe().unwrap();
        (Arc::new(Output::new(read)), write)
    }

    /// One read by a reader that has waited `waited` since the child was gone.
    /// Returns what it read and how long the reader has waited by then.
    fn read_once(output: &Arc<Output>, waited: Duration) -> (Vec<u8>, Duration) {
        let output = Arc::clone(output);
        within_timeout("reading the output", move || {
            let (mut buf, mut waited) = ([0; 64], waited);
            let len = output.read(&mut buf, &mut waited).unwrap();
            (buf[..len].to_vec(), waited)
        })
    }

    #[test]
    fn a_read_waiting_in_the_pipe_gives_up_once_the_child_is_gone() {
        // The write end stays open, as it does when the console host stays.
        let (output, _write) = output_of_a_pipe();
        let reader = Arc::clone(&output);
        let (done, read) = mpsc::channel();
        thread::spawn(move || {
            let mut waited = Duration::ZERO;
            let len = reader.read(&mut [0; 64], &mut waited).unwrap();
            let _ = done.send((len, waited));
        });
        // Time for the read to get as far as waiting in the pipe. Should it
        // not have, it gives up all the same.
        thread::sleep(Duration::from_millis(100));
        assert!(read.try_recv().is_err(), "the read did not wait");

        let patience = Duration::from_millis(200);
        within_timeout("interrupting the read", move || {
            output.child_is_gone(patience)
        });
        let (len, waited) = read
            .recv_timeout(TIMEOUT)
            .expect("the read went on waiting");
        assert_eq!(len, 0);
        assert!(waited >= patience, "the read gave up after {waited:?}");
    }

    #[test]
    fn output_waiting_when_the_child_goes_is_read_however_late() {
        let (output, write) = output_of_a_pipe();
        write.write(b"last words").unwrap();
        let patience = Duration::from_millis(50);
        output.child_is_gone(patience);
        // Longer than a reader waits for output from here on. Not a moment of
        // it is spent waiting, though.
        thread::sleep(patience * 4);
        let (read, waited) = read_once(&output, Duration::ZERO);
        assert_eq!(read, b"last words");
        assert_eq!(waited, Duration::ZERO);
    }

    #[test]
    fn output_that_comes_after_the_child_went_is_read_while_the_reader_waits() {
        let (output, write) = output_of_a_pipe();
        output.child_is_gone(TIMEOUT);
        let writing = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            write.write(b"late").unwrap();
        });
        let (read, waited) = read_once(&output, Duration::ZERO);
        assert_eq!(read, b"late");
        // The write end is gone with its thread. The stream ending is still
        // what ends the output, long before the reader would give up.
        writing.join().unwrap();
        assert!(read_once(&output, waited).0.is_empty());
    }

    #[test]
    fn a_reader_that_has_given_up_waiting_stays_at_the_end() {
        let (output, write) = output_of_a_pipe();
        let patience = Duration::from_millis(50);
        output.child_is_gone(patience);
        let (read, waited) = read_once(&output, Duration::ZERO);
        assert!(read.is_empty());
        assert!(waited >= patience, "the reader gave up after {waited:?}");

        write.write(b"too late").unwrap();
        assert!(read_once(&output, waited).0.is_empty());
    }

    #[test]
    fn dropping_the_pty_after_the_child_has_exited_is_harmless() {
        with_each_close(|close| {
            let (pty, reader) = spawn_closing(close, &shell("cmd.exe", &["/c", "echo", "hello"]));
            let session = Arc::clone(&pty.session);
            assert!(within_timeout("waiting for the child", move || {
                session.process.wait(TIMEOUT / 2)
            }));
            within_timeout("dropping the Pty", move || drop(pty));
            read_to_end(reader);
        });
    }

    #[test]
    fn dropping_the_reader_does_not_end_the_session() {
        let (mut pty, reader) = spawn_idle(Close::Native);
        drop(reader);
        let session = Arc::clone(&pty.session);
        assert!(
            !session.process.wait(Duration::from_millis(300)),
            "the child exited with the reader"
        );
        // The child still takes input, and exits when told to.
        pty.write_all(b"exit\r\n").unwrap();
        assert!(within_timeout("waiting for the child", move || {
            session.process.wait(TIMEOUT / 2)
        }));
    }

    #[test]
    fn an_emulated_blocking_close_waits_for_unread_output() {
        // The tests above prove little unless a `Close::Blocking` close really
        // does block while the console host is stuck with output.
        let (pty, reader) = spawn_flood(Close::Blocking);
        let_output_pile_up(&pty);
        let session = Arc::clone(&pty.session);
        let (done, closed) = mpsc::channel();
        thread::spawn(move || {
            session.close_console();
            let _ = done.send(());
        });
        assert!(
            closed.recv_timeout(Duration::from_secs(1)).is_err(),
            "the close returned with output still unread"
        );
        read_to_end(reader);
        closed
            .recv_timeout(TIMEOUT)
            .expect("the close did not return");
        drop(pty);
    }

    #[test]
    fn both_halves_can_move_to_another_thread() {
        fn assert_send<T: Send>() {}
        assert_send::<Pty>();
        assert_send::<PtyReader>();
    }

    #[test]
    fn the_default_shell_runs_until_told_to_exit() {
        let (mut pty, reader) = spawn(&Shell::platform_default());
        pty.write_all(b"exit\r").unwrap();
        read_to_end(reader);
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

    /// A shell that has `variables` on top of what it inherits.
    fn with_env(mut shell: Shell, variables: &[(&str, &str)]) -> Shell {
        shell.env = variables
            .iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect();
        shell
    }

    #[test]
    fn child_has_the_variables_it_is_given_and_those_it_inherits() {
        let echo = shell(
            "cmd.exe",
            &["/c", "echo", "%FERTERM_PTY_ADDED%/%SystemRoot%"],
        );
        let given = [("FERTERM_PTY_ADDED", "added-value")];
        let (_pty, reader) = spawn(&with_env(echo, &given));
        let output = read_to_end(reader);
        let system_root = env::var("SystemRoot").unwrap();
        assert!(
            output.contains(&format!("added-value/{system_root}")),
            "{output:?}"
        );
    }

    #[test]
    fn a_variable_that_is_given_replaces_the_inherited_one_whatever_its_case() {
        // SAFETY: on Windows the environment is changed through a thread-safe
        // system call, and no other test uses this variable.
        unsafe { env::set_var("FERTERM_PTY_REPLACED", "inherited-value") };
        let echo = shell("cmd.exe", &["/c", "echo", "%FERTERM_PTY_REPLACED%"]);
        let given = [("ferterm_pty_replaced", "given-value")];
        let (_pty, reader) = spawn(&with_env(echo, &given));
        let output = read_to_end(reader);
        assert!(output.contains("given-value"), "{output:?}");
        assert!(!output.contains("inherited-value"), "{output:?}");
    }

    #[test]
    fn a_variable_with_an_unusable_name_or_value_is_an_error() {
        for (name, value) in [("", "x"), ("A=B", "x"), ("A\0B", "x"), ("A", "x\0y")] {
            let given = [(name, value)];
            let result = Pty::spawn(&with_env(shell("cmd.exe", &[]), &given), Size::new(80, 24));
            let kind = result.err().map(|error| error.kind());
            assert_eq!(
                kind,
                Some(io::ErrorKind::InvalidInput),
                "{name:?}={value:?}"
            );
        }
    }

    /// The strings of an environment block, without the NULs that end them.
    fn variables_of(block: &[u16]) -> Vec<String> {
        let all = String::from_utf16(block).unwrap();
        let mut strings: Vec<&str> = all.split('\0').collect();
        // Each string ends in a NUL, and the block in one more.
        assert_eq!(strings.split_off(strings.len() - 2), ["", ""], "{all:?}");
        strings.into_iter().map(str::to_owned).collect()
    }

    fn pairs(variables: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        let owned = variables.iter();
        owned
            .map(|(name, value)| ((*name).into(), (*value).into()))
            .collect()
    }

    #[test]
    fn an_environment_has_the_inherited_variables_and_the_added_ones_in_order_of_name() {
        let inherited = pairs(&[("Path", "C:\\bin"), ("=C:", "C:\\work"), ("zeta", "1")]);
        let added = pairs(&[("Alpha", "a"), ("PATH", "D:\\tools")]);
        let block = environment_of(inherited.into_iter(), &added).unwrap();
        // A name is the same name in any case, the added one's spelling and
        // value are those that stay, and the order is that of the names
        // with their case set aside.
        assert_eq!(
            variables_of(&block),
            ["=C:=C:\\work", "Alpha=a", "PATH=D:\\tools", "zeta=1"]
        );
    }

    #[test]
    fn an_environment_of_nothing_is_two_nuls() {
        let block = environment_of(iter::empty(), &[]).unwrap();
        assert_eq!(block, [0, 0]);
        assert_eq!(
            environment_of(iter::empty(), &pairs(&[("A", "")])).unwrap(),
            [65, 61, 0, 0]
        );
    }

    #[test]
    fn a_shell_that_adds_nothing_inherits_the_environment_as_it_is() {
        assert_eq!(environment_block(&shell("cmd.exe", &[])).unwrap(), None);
        let given = [("A", "b")];
        let block = environment_block(&with_env(shell("cmd.exe", &[]), &given));
        assert!(block.unwrap().is_some());
    }

    #[test]
    fn the_exit_code_is_known_once_the_child_has_exited() {
        let (pty, reader) = spawn(&shell("cmd.exe", &["/c", "exit 7"]));
        read_to_end(reader);
        assert_eq!(pty.exit_code(), Some(7));
        let (pty, reader) = spawn(&shell("cmd.exe", &["/c", "exit 0"]));
        read_to_end(reader);
        assert_eq!(pty.exit_code(), Some(0));
    }

    #[test]
    fn the_exit_code_is_none_while_the_child_runs() {
        let (mut pty, reader) = spawn(&shell("cmd.exe", &[]));
        assert_eq!(pty.exit_code(), None);
        pty.write_all(b"exit 3\r").unwrap();
        read_to_end(reader);
        assert_eq!(pty.exit_code(), Some(3));
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let result = Pty::spawn(
            &shell("ferterm-no-such-program.exe", &[]),
            Size::new(80, 24),
        );
        assert_eq!(result.err().unwrap().kind(), io::ErrorKind::NotFound);
    }

    /// Precedes the arguments meant for a helper when this test binary is re-run
    /// as a PTY child.
    const CHILD_MARKER: &str = "ferterm-pty-child";

    /// The arguments after `CHILD_MARKER`, if this process is such a re-run.
    fn child_arguments() -> Option<Vec<String>> {
        let mut args = env::args().skip_while(|arg| arg != CHILD_MARKER);
        args.next().map(|_| args.collect())
    }

    /// A command that re-runs this test binary so that only the test `helper`
    /// runs, with `args` for it to find.
    fn this_binary_running(helper: &str, args: &[&str]) -> Shell {
        assert!(
            child_arguments().is_none(),
            "a PTY child must not start children of its own"
        );
        // The test harness takes loose arguments as test filters. With `--exact`
        // only the first one names a test, and the rest are simply carried along.
        let tests = module_path!().split_once("::").unwrap().1;
        let helper = format!("{tests}::{helper}");
        let mut all = vec![helper.as_str(), "--exact", "--nocapture", CHILD_MARKER];
        all.extend(args);
        shell(env::current_exe().unwrap().to_str().unwrap(), &all)
    }

    /// Not a test of its own: run as a PTY child, it prints its arguments.
    #[test]
    fn print_arguments_when_run_as_a_child() {
        for arg in child_arguments().unwrap_or_default() {
            println!("<{arg}>");
        }
    }

    /// Not a test of its own: run as a PTY child, it prints as many numbered
    /// lines as its argument says, all of them at once.
    #[test]
    fn print_lines_when_run_as_a_child() {
        if let Some(args) = child_arguments() {
            let count: u32 = args[0].parse().unwrap();
            let lines: String = (1..=count).map(|line| format!("line{line}\n")).collect();
            print!("{lines}");
        }
    }

    /// Not a test of its own: run as a PTY child, it leaves its console, creates
    /// the file named by its argument to say so, and then stays alive. Closing
    /// the console no longer reaches it.
    #[test]
    fn detach_from_the_console_when_run_as_a_child() {
        if let Some(args) = child_arguments() {
            // SAFETY: the call has no preconditions.
            unsafe { FreeConsole() };
            fs::write(&args[0], b"").unwrap();
            thread::sleep(TIMEOUT * 4);
        }
    }

    /// Not a test of its own: run as a PTY child, it waits until its console has
    /// the number of columns and rows given as its arguments, then says so. It
    /// gives up without a word after a while.
    #[test]
    fn report_the_console_size_when_run_as_a_child() {
        let Some(args) = child_arguments() else {
            return;
        };
        let wanted: (i16, i16) = (args[0].parse().unwrap(), args[1].parse().unwrap());
        let start = Instant::now();
        while start.elapsed() < TIMEOUT / 2 {
            let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
            // SAFETY: a failure leaves `info` as it is, which is valid for writes.
            unsafe { GetConsoleScreenBufferInfo(GetStdHandle(STD_OUTPUT_HANDLE), &mut info) };
            let window = info.srWindow;
            let size = (
                window.Right - window.Left + 1,
                window.Bottom - window.Top + 1,
            );
            if size == wanted {
                println!("<resized>");
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Not a test of its own: run as a PTY child, it prints back what it is
    /// sent, up to the first Enter. Then it says how much that was and whether
    /// it was the start of `counting`.
    #[test]
    fn echo_the_input_when_run_as_a_child() {
        if child_arguments().is_none() {
            return;
        }
        let stdin = io::stdin();
        // SAFETY: the handle is this process's standard input and stays open.
        // A mode of zero makes reads return input as it arrives, unedited and
        // without the console echoing it.
        assert_ne!(
            unsafe { SetConsoleMode(stdin.as_raw_handle(), 0) },
            0,
            "the input is not a console"
        );

        let mut input = stdin.lock();
        let mut expected = counting();
        let mut count = 0;
        let mut buf = [0; 4096];
        loop {
            let len = input.read(&mut buf).unwrap();
            assert!(len > 0, "the input ended");
            for &byte in &buf[..len] {
                // The verdict gets a line to itself: the terminal breaks up
                // text that runs past the end of a row.
                if byte == b'\r' {
                    println!("\n<{count} bytes in order>");
                    return;
                }
                if expected.next() != Some(byte) {
                    println!("\n<byte {count} is out of order>");
                    return;
                }
                count += 1;
            }
            print!("{}", String::from_utf8_lossy(&buf[..len]));
        }
    }

    #[test]
    fn arguments_reach_the_child_unchanged() {
        let tricky = [
            "two words",
            r#"say "hi" twice"#,
            r"C:\dir with space\",
            "",
            r#"back\\"slash"#,
            "plain",
        ];
        let helper = "print_arguments_when_run_as_a_child";
        let (_pty, reader) = spawn(&this_binary_running(helper, &tricky));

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
