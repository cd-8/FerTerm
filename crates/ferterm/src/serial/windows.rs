//! The Windows serial port: a COM port opened for overlapped I/O.
//!
//! How a session is put together, all of it private to this file:
//!
//! - The port is opened for overlapped I/O, because a handle that is not lets
//!   Windows run one call on it at a time: a read that waits for the device
//!   would hold up every write, and the owner's writes would wait for the
//!   device to say something. Overlapped, a read and a write can both be
//!   under way, each on a thread of its own.
//! - A read waits for the first byte and returns as soon as there is one, with
//!   all that has arrived by then. That is what the timeouts the port is given
//!   mean: with the interval and the multiplier at their largest, the total
//!   timeout is how long the read waits for a first byte, and it is set to
//!   about forty-nine days, the longest there is. A read that does end empty,
//!   by that timeout, is simply asked again. So an idle port costs no
//!   processor time: the reader is asleep in the system until something
//!   arrives.
//! - Every wait is for two things: the transfer, and an event that is signalled
//!   when the [`Serial`] is dropped. The second is how a read that has no byte
//!   to wait for is made to end, and a write that the device does not take (a
//!   port held by flow control, say). The transfer is then cancelled, and
//!   waited for until the system is through with it, because it is using memory
//!   that this side has to keep until then.
//! - Writing is done by a thread of its own, from a queue, so that the owner
//!   never waits for a slow port.
//! - The port is closed once the `Serial`, the reader and the writer thread
//!   have all let go of it, which is a moment after the `Serial` is dropped.
//!
//! A port that is unplugged ends the transfers with an error, and the reader
//! passes it on. A port whose driver ends reads with no bytes at once, which a
//! driver should not do, is told from a read that timed out by how soon it
//! ended, and is asked again at a pause: a poll that is slow, not a loop that
//! spins.

use std::io::{self, Read, Write};
use std::mem;
use std::ptr;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use ferterm_core::Size;
use windows_sys::Win32::Devices::Communication::{
    COMMTIMEOUTS, ClearCommError, DCB, EVENPARITY, GetCommState, MARKPARITY, NOPARITY, ODDPARITY,
    ONE5STOPBITS, ONESTOPBIT, PURGE_RXABORT, PURGE_RXCLEAR, PURGE_TXABORT, PURGE_TXCLEAR,
    PurgeComm, SPACEPARITY, SetCommState, SetCommTimeouts, SetupComm, TWOSTOPBITS,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, GENERIC_READ, GENERIC_WRITE,
    HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, OPEN_EXISTING, ReadFile, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ, RegCloseKey, RegEnumValueW, RegOpenKeyExW,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};
use windows_sys::core::BOOL;

use super::settings::{DataBits, FlowControl, Parity, Settings, StopBits};

/// How much the driver is asked to keep of what arrives before the reader has
/// taken it, and of what is written before the line has taken it. The driver
/// may use others. A device that is fast must not lose bytes while the reader
/// is slow for a moment, so the first is larger than the usual.
const INPUT_BUFFER: u32 = 64 * 1024;
const OUTPUT_BUFFER: u32 = 16 * 1024;

/// How long a read waits for a first byte before it is asked again: the most
/// the system allows, which is about forty-nine days.
const READ_TIMEOUT_MILLIS: u32 = u32::MAX - 1;

/// A read that ended empty sooner than this did not time out: the driver does
/// not wait for bytes as it is asked to.
const TIMED_OUT_AT_LEAST: Duration = Duration::from_millis(10);

/// How long a reader pauses before asking again, when it is told that a read
/// that ended empty did not wait.
const SLOW_POLL: Duration = Duration::from_millis(50);

/// The most handed to the port in one write, so that a long text is written in
/// pieces and abandoning it takes no longer than one of them.
const WRITE_PIECE: usize = 16 * 1024;

/// The controlling half of a serial session: writes what is typed to the device
/// and, when dropped, closes the port.
///
/// Writing sends bytes to the device. A write never blocks, however much is
/// written and whether or not the device is taking it. All of the bytes are
/// accepted at once, and they reach the port in the order they were written.
/// Until the port takes them they are held in memory, and nothing limits how
/// much that is except how much is written.
///
/// A write never fails either, so it does not tell what becomes of the bytes.
/// Input that has not been sent when the port goes away is discarded, and so is
/// input written after that. The way to learn that the port is gone is the
/// end of the [`SerialReader`]. Flushing does nothing: it does not wait for
/// the line.
///
/// Dropping a `Serial` never blocks, whether or not anyone is reading the reader
/// and however much input has yet to be sent; that input is discarded. The
/// reader reaches its end, and the port is closed as soon as the reader has
/// seen to that, which is straight away if it is waiting for bytes.
///
/// A `Serial` can be moved to another thread.
pub struct Serial {
    port: Arc<Port>,
    /// Feeds the writer thread, and has no bound. Each element is what one
    /// write was given. The thread ends when this is dropped.
    queue: Sender<Box<[u8]>>,
}

/// The reading half of a serial session: everything the device sends, as bytes.
///
/// `read` blocks until at least one byte has arrived, and returns all that
/// there is up to the size of the buffer; a reader belongs on a thread of its
/// own, and is `Send` for that purpose. `Ok(0)` is returned once the [`Serial`]
/// has been dropped, and every later read returns `Ok(0)` as well. The port
/// failing, as it does when an adapter is unplugged, is an error, and so are
/// later reads.
///
/// Bytes that are not read are not discarded: the driver keeps them until its
/// buffer is full, and then drops the newest.
pub struct SerialReader {
    port: Arc<Port>,
    /// Signalled when a read is done; reads are made one at a time, so one is
    /// enough.
    done: Handle,
}

impl Serial {
    /// Opens the port named in `settings` and sets it up as they say. The port
    /// is not shared: it stays open for this session alone, until the session
    /// is over. The line starts out with DTR and RTS raised, unless RTS/CTS flow
    /// control is chosen, in which case RTS is the receiver's to raise and
    /// lower.
    ///
    /// # Errors
    ///
    /// - `InvalidInput`: the settings cannot be used (see [`Settings::validate`])
    ///   or the port is not named as a serial port is: letters, digits,
    ///   hyphens, underscores and dots.
    /// - `NotFound`: there is no such port. That is also what a USB adapter
    ///   gives when it is not plugged in.
    /// - `PermissionDenied`: something else has the port open.
    /// - Another kind: the port is no serial port, or its driver does not take
    ///   the settings, such as a speed it cannot do.
    ///
    /// All of them say which port it was.
    pub fn open(settings: &Settings) -> io::Result<(Serial, SerialReader)> {
        settings
            .validate()
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidInput, err))?;
        let path = device_path(&settings.port)?;
        let named =
            |err: io::Error| io::Error::new(err.kind(), format!("{}: {err}", settings.port));

        // SAFETY: `path` ends in a NUL and lives until the call returns. Null
        // attributes and template are allowed. The sharing is none, which is
        // how a serial port is opened: it has one user at a time.
        let file = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                ptr::null_mut(),
            )
        };
        if file == INVALID_HANDLE_VALUE {
            return Err(named(io::Error::last_os_error()));
        }
        let port = Port::new(Handle(file))?;
        configure(&port.file, settings).map_err(named)?;
        Serial::start(port)
    }

    /// Starts the writer thread for `port`, which has been set up.
    fn start(port: Port) -> io::Result<(Serial, SerialReader)> {
        let port = Arc::new(port);
        let (queue, queued) = mpsc::channel();
        let written = Handle::event()?;
        let done = Handle::event()?;
        let writer = Arc::clone(&port);
        thread::Builder::new()
            .name("serial-write".into())
            .spawn(move || write_queued(&writer, &written, queued))?;
        Ok((
            Serial {
                port: Arc::clone(&port),
                queue,
            },
            SerialReader { port, done },
        ))
    }

    /// Does nothing: a serial port has no size to tell the device. It is here so
    /// that a pane can treat a port and a PTY alike.
    pub fn resize(&self, _size: Size) -> io::Result<()> {
        Ok(())
    }
}

impl Write for Serial {
    /// Accepts all of `buf` and returns at once. The result is always
    /// `Ok(buf.len())`.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !buf.is_empty() {
            // Fails once the writer thread has ended because the port has
            // failed or the session is over. There is nothing to write to then.
            let _ = self.queue.send(buf.into());
        }
        Ok(buf.len())
    }

    /// Does nothing, and always returns `Ok`. In particular it does not wait
    /// for the line to be through with what was written.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Serial {
    fn drop(&mut self) {
        // Ends the transfers that are waiting, on the reader's thread and the
        // writer's. Nothing here waits for that to happen.
        self.port.stop.signal();
    }
}

impl Read for SerialReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            if self.port.stopped() {
                return Ok(0);
            }
            let started = Instant::now();
            match self.port.read(&self.done, buf)? {
                None => return Ok(0),
                Some(read @ 1..) => return Ok(read),
                // The timeout, or a driver that does not wait.
                Some(0) => {}
            }
            if !self.port.is_there() {
                return Err(io::Error::new(
                    io::ErrorKind::NotConnected,
                    "the serial port is gone",
                ));
            }
            if started.elapsed() < TIMED_OUT_AT_LEAST && self.port.stop.wait(SLOW_POLL) {
                return Ok(0);
            }
        }
    }
}

/// The writer thread's whole job: writes what is queued to the port, in order,
/// until the session is over, the port fails, or the `Serial` is gone.
///
/// Returning drops `queued`, and whatever is queued after that is dropped too.
fn write_queued(port: &Port, written: &Handle, queued: Receiver<Box<[u8]>>) {
    // The thread waits here while the queue is empty, and is woken to an end
    // when the `Serial` is dropped meanwhile, which takes the queue with it.
    for bytes in queued {
        let mut rest = &bytes[..];
        while !rest.is_empty() {
            if port.stopped() {
                return;
            }
            let piece = &rest[..rest.len().min(WRITE_PIECE)];
            match port.write(written, piece) {
                Ok(Some(count @ 1..)) => rest = &rest[count..],
                // Stopped, failed, or made no headway.
                _ => return,
            }
        }
    }
}

/// A port that has been opened, with what ends its session. The handle is
/// closed when the last that holds the port lets go of it.
struct Port {
    /// The port, opened for overlapped I/O.
    file: Handle,
    /// An event that stays signalled once the `Serial` has been dropped.
    stop: Handle,
}

impl Port {
    fn new(file: Handle) -> io::Result<Self> {
        Ok(Port {
            file,
            stop: Handle::event()?,
        })
    }

    /// Whether the `Serial` has been dropped.
    fn stopped(&self) -> bool {
        self.stop.wait(Duration::ZERO)
    }

    /// Whether the port still answers. This is for a port that has let a read
    /// end empty, to tell one that is quiet from one that has gone away.
    fn is_there(&self) -> bool {
        let mut errors = 0;
        // SAFETY: the handle is valid for as long as `self` lives. Only the
        // errors are asked for, through a pointer valid for writes of one
        // `u32`; the status may be null.
        unsafe { ClearCommError(self.file.0, &mut errors, ptr::null_mut()) != 0 }
    }

    /// Reads what there is into `buf`, waiting for a first byte. Returns how
    /// many bytes there were (none after a timeout) or `None` if the session
    /// ended while waiting.
    fn read(&self, done: &Handle, buf: &mut [u8]) -> io::Result<Option<usize>> {
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: `buf` is valid for writes of `len` bytes, and this does not
        // return before the system is through with it (see `transfer`). The
        // count of bytes is left to the OVERLAPPED, as it is for any I/O that
        // may be pending.
        self.transfer(done, |overlapped| unsafe {
            ReadFile(
                self.file.0,
                buf.as_mut_ptr(),
                len,
                ptr::null_mut(),
                overlapped,
            )
        })
    }

    /// Writes `bytes`, waiting until the line has taken them. Returns how many
    /// of them it took, or `None` if the session ended while waiting.
    fn write(&self, done: &Handle, bytes: &[u8]) -> io::Result<Option<usize>> {
        let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        // SAFETY: `bytes` is valid for reads of `len` bytes, and this does not
        // return before the system is through with it (see `transfer`).
        self.transfer(done, |overlapped| unsafe {
            WriteFile(
                self.file.0,
                bytes.as_ptr(),
                len,
                ptr::null_mut(),
                overlapped,
            )
        })
    }

    /// Starts a transfer with `start`, which is given the OVERLAPPED to use and
    /// returns what the system call returned, and waits for it to end or for the
    /// session to. Returns how many bytes were transferred, or `None` for the
    /// end of the session.
    ///
    /// The transfer is over, or cancelled and then over, when this returns, so
    /// that the system is no longer using the memory that `start` gave it.
    fn transfer(
        &self,
        done: &Handle,
        start: impl FnOnce(*mut OVERLAPPED) -> BOOL,
    ) -> io::Result<Option<usize>> {
        let mut overlapped = OVERLAPPED {
            hEvent: done.0,
            ..OVERLAPPED::default()
        };
        if start(&mut overlapped) == 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                return Err(err);
            }
        }

        // The transfer's own event is first, so that when both are signalled
        // what was transferred is not thrown away for a session that is ending
        // anyway.
        let events = [done.0, self.stop.0];
        // SAFETY: `events` holds two valid handles and outlives the call.
        let woken = unsafe { WaitForMultipleObjects(2, events.as_ptr(), 0, INFINITE) };
        let transferred_by_itself = woken == WAIT_OBJECT_0;
        if !transferred_by_itself {
            // SAFETY: the handle is valid, and `overlapped` is the structure the
            // transfer was started with. If it has ended already this does
            // nothing.
            unsafe { CancelIoEx(self.file.0, &overlapped) };
        }
        let mut transferred = 0;
        // SAFETY: the same structure again; it is valid for reads, and
        // `transferred` for writes of one `u32`. The call waits until the
        // transfer has ended, which it has already unless it was cancelled just
        // now.
        let ok = unsafe { GetOverlappedResult(self.file.0, &overlapped, &mut transferred, 1) };
        if !transferred_by_itself {
            return Ok(None);
        }
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Some(transferred as usize))
    }
}

/// An owned kernel handle, closed when dropped: a port or an event.
struct Handle(HANDLE);

// SAFETY: a kernel handle names a process-wide object and is not tied to the
// thread that opened it, and the calls made on these handles (transfers, waits,
// signalling) may all be made from several threads at once.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Handle {
    /// Creates an event that stays signalled once `signal` has been called, or
    /// once a transfer using it has ended, until the next transfer starts.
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

    /// Waits for an event to be signalled. Returns whether that happened within
    /// `timeout`.
    fn wait(&self, timeout: Duration) -> bool {
        let millis = u32::try_from(timeout.as_millis()).unwrap_or(INFINITE - 1);
        // SAFETY: the handle is valid for as long as `self` lives.
        unsafe { WaitForSingleObject(self.0, millis) == WAIT_OBJECT_0 }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is valid, owned by `self` and not used again.
        unsafe { CloseHandle(self.0) };
    }
}

/// The path that opens the port named `port`: `\\.\COM3` for `COM3`, which is
/// what ports above `COM9` need and the others take as well.
///
/// The name has to look like that of a port, so that a name that is a path to
/// something else is not opened as one.
fn device_path(port: &str) -> io::Result<Vec<u16>> {
    const PREFIX: &str = r"\\.\";
    let name = port.strip_prefix(PREFIX).unwrap_or(port);
    let is_name = name.chars().any(|c| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if !is_name {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("`{port}` is not the name of a serial port, which is like COM3"),
        ));
    }
    Ok(format!("{PREFIX}{name}")
        .encode_utf16()
        .chain([0])
        .collect())
}

/// What the driver is asked to do, taking the settings from the driver's own
/// state first, so that what is not set here stays what the driver chose.
fn configure(file: &Handle, settings: &Settings) -> io::Result<()> {
    // The driver may keep other sizes than the ones asked for, or ignore the
    // request; neither is a reason to fail.
    // SAFETY: the handle is valid for as long as `file` lives.
    unsafe { SetupComm(file.0, INPUT_BUFFER, OUTPUT_BUFFER) };

    let mut dcb = DCB {
        DCBlength: mem::size_of::<DCB>() as u32,
        ..DCB::default()
    };
    // SAFETY: the handle is valid, and `dcb` is valid for writes.
    if unsafe { GetCommState(file.0, &mut dcb) } == 0 {
        return Err(io::Error::last_os_error());
    }
    apply(&mut dcb, settings);
    // SAFETY: the handle is valid, and `dcb` is valid for reads.
    if unsafe { SetCommState(file.0, &dcb) } == 0 {
        let err = io::Error::last_os_error();
        return Err(io::Error::new(
            err.kind(),
            format!("the port does not accept these settings ({err})"),
        ));
    }

    // A read waits for its first byte, however long that takes, and returns
    // with it (see the top of this file). A write has no timeout.
    let timeouts = COMMTIMEOUTS {
        ReadIntervalTimeout: u32::MAX,
        ReadTotalTimeoutMultiplier: u32::MAX,
        ReadTotalTimeoutConstant: READ_TIMEOUT_MILLIS,
        WriteTotalTimeoutMultiplier: 0,
        WriteTotalTimeoutConstant: 0,
    };
    // SAFETY: the handle is valid, and `timeouts` is valid for reads.
    if unsafe { SetCommTimeouts(file.0, &timeouts) } == 0 {
        return Err(io::Error::last_os_error());
    }

    // Whatever the port held from before this session is not part of it. Not
    // being able to clear it is no reason to fail.
    // SAFETY: the handle is valid for as long as `file` lives.
    unsafe {
        PurgeComm(
            file.0,
            PURGE_RXABORT | PURGE_RXCLEAR | PURGE_TXABORT | PURGE_TXCLEAR,
        )
    };
    Ok(())
}

// The flags in a DCB, which windows-sys gives as one `u32` of bits.
const F_BINARY: u32 = 1 << 0;
const F_PARITY: u32 = 1 << 1;
const F_OUTX_CTS_FLOW: u32 = 1 << 2;
const F_OUTX_DSR_FLOW: u32 = 1 << 3;
const F_DTR_CONTROL: u32 = 0b11 << 4;
const F_DSR_SENSITIVITY: u32 = 1 << 6;
const F_TX_CONTINUE_ON_XOFF: u32 = 1 << 7;
const F_OUT_X: u32 = 1 << 8;
const F_IN_X: u32 = 1 << 9;
const F_ERROR_CHAR: u32 = 1 << 10;
const F_NULL: u32 = 1 << 11;
const F_RTS_CONTROL: u32 = 0b11 << 12;
const F_ABORT_ON_ERROR: u32 = 1 << 14;

/// The values of the two-bit DTR and RTS fields: raised, or (for RTS) left to
/// the driver to raise and lower as its input fills.
const DTR_CONTROL_ENABLE: u32 = 1 << 4;
const RTS_CONTROL_ENABLE: u32 = 1 << 12;
const RTS_CONTROL_HANDSHAKE: u32 = 2 << 12;

/// The characters that stop and start the sender, which the standard fixes.
const XON: i8 = 0x11;
const XOFF: i8 = 0x13;

/// Puts `settings` in `dcb`.
fn apply(dcb: &mut DCB, settings: &Settings) {
    dcb.BaudRate = settings.baud;
    dcb.ByteSize = match settings.data_bits {
        DataBits::Five => 5,
        DataBits::Six => 6,
        DataBits::Seven => 7,
        DataBits::Eight => 8,
    };
    dcb.Parity = match settings.parity {
        Parity::None => NOPARITY,
        Parity::Odd => ODDPARITY,
        Parity::Even => EVENPARITY,
        Parity::Mark => MARKPARITY,
        Parity::Space => SPACEPARITY,
    };
    dcb.StopBits = match settings.stop_bits {
        StopBits::One => ONESTOPBIT,
        StopBits::OneAndAHalf => ONE5STOPBITS,
        StopBits::Two => TWOSTOPBITS,
    };

    // Everything the settings do not name is off: no errors that abort the
    // transfers until they are cleared (which would end a read for a bad byte),
    // no stripping of nulls, no replacing of bytes with parity errors.
    let mut flags = F_BINARY | F_TX_CONTINUE_ON_XOFF | DTR_CONTROL_ENABLE | RTS_CONTROL_ENABLE;
    if settings.parity != Parity::None {
        flags |= F_PARITY;
    }
    match settings.flow_control {
        FlowControl::None => {}
        FlowControl::XonXoff => flags |= F_OUT_X | F_IN_X,
        FlowControl::RtsCts => {
            flags = (flags & !F_RTS_CONTROL) | RTS_CONTROL_HANDSHAKE | F_OUTX_CTS_FLOW;
        }
    }
    dcb._bitfield = flags;
    dcb.XonChar = XON;
    dcb.XoffChar = XOFF;
    dcb.ErrorChar = 0;
    dcb.EofChar = 0;
    dcb.EvtChar = 0;
}

/// The names of the serial ports in the registry's list of them, which the
/// drivers keep: one value for each port that is there, holding its name. A
/// list that cannot be read is an empty one.
pub(super) fn port_names() -> Vec<String> {
    /// A key has this many values at most, as far as anyone has seen. This
    /// bounds the loop in case the key changes while it is read.
    const MOST_VALUES: u32 = 4096;

    let subkey: Vec<u16> = r"HARDWARE\DEVICEMAP\SERIALCOMM"
        .encode_utf16()
        .chain([0])
        .collect();
    let mut key: HKEY = ptr::null_mut();
    // SAFETY: `subkey` ends in a NUL and lives until the call returns, and `key`
    // is valid for writes.
    if unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, subkey.as_ptr(), 0, KEY_READ, &mut key) }
        != ERROR_SUCCESS
    {
        return Vec::new();
    }

    let mut names = Vec::new();
    for index in 0..MOST_VALUES {
        let mut value_name = [0u16; 256];
        let mut value_name_len = value_name.len() as u32;
        let mut data = [0u16; 128];
        let mut data_len = mem::size_of_val(&data) as u32;
        let mut kind = 0;
        // SAFETY: the key is open. Each pointer is valid for writes of the size
        // given with it, in characters for the name and in bytes for the data,
        // and the reserved one is null.
        let status = unsafe {
            RegEnumValueW(
                key,
                index,
                value_name.as_mut_ptr(),
                &mut value_name_len,
                ptr::null(),
                &mut kind,
                data.as_mut_ptr().cast(),
                &mut data_len,
            )
        };
        match status {
            ERROR_NO_MORE_ITEMS => break,
            // A value that does not fit the buffers is not a port's name.
            ERROR_SUCCESS if kind == REG_SZ => {
                let text = &data[..(data_len as usize / 2).min(data.len())];
                let end = text
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(text.len());
                let name = String::from_utf16_lossy(&text[..end]);
                if !name.is_empty() {
                    names.push(name);
                }
            }
            _ => {}
        }
    }
    // SAFETY: the key is open and not used again.
    unsafe { RegCloseKey(key) };
    names
}

#[cfg(test)]
pub(super) mod tests {
    use std::fs::{File, OpenOptions};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::{process, thread};

    use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows_sys::Win32::System::Pipes::{
        CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    use super::*;

    /// Longer than any step of a test should take, even on a busy machine.
    const TIMEOUT: Duration = Duration::from_secs(30);

    /// A port that no machine has: ports are numbered far below this.
    const NO_SUCH_PORT: &str = "COM998";

    fn dcb_for(settings: &Settings) -> DCB {
        let mut dcb = DCB::default();
        apply(&mut dcb, settings);
        dcb
    }

    fn settings(frame: &str, flow: FlowControl) -> Settings {
        Settings {
            baud: 9600,
            flow_control: flow,
            ..Settings::new("COM1").with_frame(frame.parse().unwrap())
        }
    }

    fn is_set(dcb: &DCB, flag: u32) -> bool {
        dcb._bitfield & flag == flag
    }

    // The tests that open a port stop short of a real one: whatever ports the
    // machine has are somebody's, and opening one can reset the device on it.

    #[test]
    fn a_port_that_does_not_exist_is_a_clean_error_that_names_it() {
        let err = Serial::open(&Settings::new(NO_SUCH_PORT))
            .err()
            .expect("there is no such port");
        assert_eq!(err.kind(), io::ErrorKind::NotFound, "{err}");
        assert!(err.to_string().contains(NO_SUCH_PORT), "{err}");
    }

    #[test]
    fn a_port_is_opened_by_its_device_path_which_ports_above_com9_need() {
        for (name, path) in [("COM3", "COM3"), ("COM12", "COM12"), ("COM255", "COM255")] {
            let wide = device_path(name).unwrap();
            assert_eq!(wide.last(), Some(&0));
            let opened = String::from_utf16(&wide[..wide.len() - 1]).unwrap();
            assert_eq!(opened, format!(r"\\.\{path}"));
        }
    }

    #[test]
    fn a_name_that_already_has_the_device_prefix_is_kept() {
        let wide = device_path(r"\\.\COM3").unwrap();
        assert_eq!(
            String::from_utf16(&wide[..wide.len() - 1]).unwrap(),
            r"\\.\COM3"
        );
    }

    #[test]
    fn a_name_that_is_a_path_to_something_else_is_refused_before_anything_is_opened() {
        for name in [
            "",
            "COM3:",
            "COM 3",
            r"C:\Windows\notepad.exe",
            r"\\.\pipe\something",
            r"\\server\share",
            r"\\.\",
            "..",
            "COM3\0",
            "../COM3",
        ] {
            let err = Serial::open(&Settings::new(name))
                .err()
                .expect("this is no port");
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{name:?}");
        }
    }

    #[test]
    fn settings_that_cannot_go_together_are_refused_before_anything_is_opened() {
        let five_and_two = Settings {
            data_bits: DataBits::Five,
            stop_bits: StopBits::Two,
            ..Settings::new(NO_SUCH_PORT)
        };
        let err = Serial::open(&five_and_two).err().unwrap();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        let no_speed = Settings {
            baud: 0,
            ..Settings::new(NO_SUCH_PORT)
        };
        let err = Serial::open(&no_speed).err().unwrap();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn the_frame_and_the_speed_are_put_in_the_dcb() {
        let dcb = dcb_for(&Settings {
            baud: 57_600,
            ..settings("7E2", FlowControl::None)
        });
        assert_eq!(dcb.BaudRate, 57_600);
        assert_eq!(dcb.ByteSize, 7);
        assert_eq!(dcb.Parity, EVENPARITY);
        assert_eq!(dcb.StopBits, TWOSTOPBITS);
    }

    #[test]
    fn every_parity_and_every_stop_bit_has_its_own_value_in_the_dcb() {
        for (text, parity) in [
            ("8N1", NOPARITY),
            ("8O1", ODDPARITY),
            ("8E1", EVENPARITY),
            ("8M1", MARKPARITY),
            ("8S1", SPACEPARITY),
        ] {
            assert_eq!(dcb_for(&settings(text, FlowControl::None)).Parity, parity);
        }
        for (text, bits) in [
            ("8N1", ONESTOPBIT),
            ("5N1.5", ONE5STOPBITS),
            ("8N2", TWOSTOPBITS),
        ] {
            assert_eq!(dcb_for(&settings(text, FlowControl::None)).StopBits, bits);
        }
        for (text, bits) in [("5N1", 5), ("6N1", 6), ("7N1", 7), ("8N1", 8)] {
            assert_eq!(dcb_for(&settings(text, FlowControl::None)).ByteSize, bits);
        }
    }

    #[test]
    fn parity_is_checked_only_when_there_is_some() {
        assert!(!is_set(
            &dcb_for(&settings("8N1", FlowControl::None)),
            F_PARITY
        ));
        for parity in ["8O1", "8E1", "8M1", "8S1"] {
            assert!(is_set(
                &dcb_for(&settings(parity, FlowControl::None)),
                F_PARITY
            ));
        }
    }

    #[test]
    fn with_no_flow_control_the_lines_are_raised_and_nothing_waits_for_the_other_end() {
        let dcb = dcb_for(&settings("8N1", FlowControl::None));
        assert!(is_set(&dcb, F_BINARY));
        assert_eq!(dcb._bitfield & F_DTR_CONTROL, DTR_CONTROL_ENABLE);
        assert_eq!(dcb._bitfield & F_RTS_CONTROL, RTS_CONTROL_ENABLE);
        for flag in [F_OUTX_CTS_FLOW, F_OUTX_DSR_FLOW, F_OUT_X, F_IN_X] {
            assert!(!is_set(&dcb, flag), "{flag:#b}");
        }
    }

    #[test]
    fn software_flow_control_stops_and_starts_by_the_xon_and_xoff_characters() {
        let dcb = dcb_for(&settings("8N1", FlowControl::XonXoff));
        assert!(is_set(&dcb, F_OUT_X) && is_set(&dcb, F_IN_X));
        assert!(!is_set(&dcb, F_OUTX_CTS_FLOW));
        assert_eq!(dcb._bitfield & F_RTS_CONTROL, RTS_CONTROL_ENABLE);
        assert_eq!((dcb.XonChar, dcb.XoffChar), (0x11, 0x13));
    }

    #[test]
    fn hardware_flow_control_waits_for_cts_and_leaves_rts_to_the_driver() {
        let dcb = dcb_for(&settings("8N1", FlowControl::RtsCts));
        assert!(is_set(&dcb, F_OUTX_CTS_FLOW));
        assert_eq!(dcb._bitfield & F_RTS_CONTROL, RTS_CONTROL_HANDSHAKE);
        assert!(!is_set(&dcb, F_OUT_X) && !is_set(&dcb, F_IN_X));
        assert_eq!(dcb._bitfield & F_DTR_CONTROL, DTR_CONTROL_ENABLE);
    }

    #[test]
    fn a_transfer_never_ends_for_an_error_in_the_data_or_a_null_byte() {
        for flow in [FlowControl::None, FlowControl::XonXoff, FlowControl::RtsCts] {
            let dcb = dcb_for(&settings("8E1", flow));
            for flag in [
                F_ABORT_ON_ERROR,
                F_ERROR_CHAR,
                F_NULL,
                F_DSR_SENSITIVITY,
                F_OUTX_DSR_FLOW,
            ] {
                assert!(!is_set(&dcb, flag), "{flag:#b} with {flow}");
            }
        }
    }

    // The rest of the tests run a session over a named pipe, which has what the
    // session needs of a port: it is opened for overlapped I/O, a read waits
    // for bytes and returns with the first of them, and it ends when the other
    // side does.

    /// A `Serial` that is one end of a named pipe, as a stand-in for a port,
    /// and the other end of it, which plays the device. The pane tests of the
    /// app use it, since opening a real port is not for a test.
    pub(crate) fn pipe() -> (Serial, SerialReader, File) {
        static NUMBER: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            r"\\.\pipe\ferterm-serial-test-{}-{}",
            process::id(),
            NUMBER.fetch_add(1, Ordering::Relaxed)
        );
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` ends in a NUL and lives until the call returns; the
        // attributes may be null.
        let server = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                4096,
                4096,
                0,
                ptr::null(),
            )
        };
        assert_ne!(
            server,
            INVALID_HANDLE_VALUE,
            "{}",
            io::Error::last_os_error()
        );
        let port = Port::new(Handle(server)).unwrap();
        let device = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&name)
            .unwrap();
        let (serial, reader) = Serial::start(port).unwrap();
        (serial, reader, device)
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
        result
            .recv_timeout(TIMEOUT)
            .unwrap_or_else(|_| panic!("timed out: {what}"))
    }

    #[test]
    fn a_read_waits_for_what_the_device_sends_and_returns_with_it() {
        let (_serial, mut reader, mut device) = pipe();
        let sending = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            device.write_all(b"OK\r\n").unwrap();
            device
        });
        let read = within_timeout("a read of what the device sends", move || {
            let mut buf = [0; 100];
            let len = reader.read(&mut buf).unwrap();
            buf[..len].to_vec()
        });
        assert_eq!(read, b"OK\r\n");
        sending.join().unwrap();
    }

    #[test]
    fn a_read_takes_all_that_has_arrived_up_to_the_size_of_the_buffer() {
        let (_serial, mut reader, mut device) = pipe();
        device.write_all(b"0123456789").unwrap();
        let mut buf = [0; 4];
        let mut got = Vec::new();
        while got.len() < 10 {
            let len = reader.read(&mut buf).unwrap();
            assert!(1 <= len && len <= buf.len());
            got.extend_from_slice(&buf[..len]);
        }
        assert_eq!(got, b"0123456789");
    }

    #[test]
    fn what_is_written_reaches_the_device_in_order() {
        let (mut serial, _reader, mut device) = pipe();
        serial.write_all(b"AT").unwrap();
        serial.write_all(b"+CSQ").unwrap();
        serial.write_all(b"").unwrap();
        serial.write_all(b"\r").unwrap();
        let mut got = [0; 7];
        device.read_exact(&mut got).unwrap();
        assert_eq!(&got, b"AT+CSQ\r");
    }

    #[test]
    fn a_long_write_is_sent_whole_and_in_order() {
        let (mut serial, _reader, mut device) = pipe();
        let bytes: Vec<u8> = (0..300_000u32).map(|n| (n % 251) as u8).collect();
        serial.write_all(&bytes).unwrap();
        let expected = bytes.len();
        let got = within_timeout("reading what was written", move || {
            let mut got = vec![0; expected];
            device.read_exact(&mut got).unwrap();
            got
        });
        assert_eq!(got, bytes);
    }

    #[test]
    fn writing_never_blocks_and_dropping_ends_the_session_of_a_device_that_does_not_read() {
        let (mut serial, mut reader, device) = pipe();
        let reading = thread::spawn(move || reader.read(&mut [0; 16]));
        thread::sleep(Duration::from_millis(50));

        // Far more than the pipe holds, to a device that reads none of it.
        let started = Instant::now();
        let chunk = vec![b'x'; 1024 * 1024];
        for _ in 0..8 {
            serial.write_all(&chunk).unwrap();
        }
        assert!(started.elapsed() < TIMEOUT / 2);

        drop(serial);
        let read = within_timeout("the end of the read", move || reading.join().unwrap());
        assert_eq!(read.unwrap(), 0);
        // The writer is stuck in the middle of a write to the full pipe, and
        // its giving up is what lets the port go: the device sees the pipe end.
        // What the pipe held may be read first.
        within_timeout("the port to be closed", move || {
            let mut device = device;
            let mut buf = [0; 8192];
            while let Ok(1..) = device.read(&mut buf) {}
        });
    }

    #[test]
    fn dropping_the_serial_ends_a_read_that_is_waiting() {
        let (serial, mut reader, _device) = pipe();
        let reading = thread::spawn(move || reader.read(&mut [0; 16]).unwrap());
        thread::sleep(Duration::from_millis(100));
        assert!(!reading.is_finished(), "nothing has been sent");
        drop(serial);
        let read = within_timeout("the end of the read", move || reading.join().unwrap());
        assert_eq!(read, 0);
    }

    #[test]
    fn once_the_session_is_over_every_read_is_the_end() {
        let (serial, mut reader, mut device) = pipe();
        drop(serial);
        device.write_all(b"too late").unwrap();
        for _ in 0..3 {
            assert_eq!(reader.read(&mut [0; 16]).unwrap(), 0);
        }
    }

    #[test]
    fn a_device_that_goes_away_ends_the_reads_and_does_not_spin() {
        let (_serial, mut reader, device) = pipe();
        let reading = thread::spawn(move || {
            let started = Instant::now();
            let mut reads = 0;
            let mut buf = [0; 16];
            // Reads until one fails, or ends, which it must, and counts them.
            let end = loop {
                reads += 1;
                match reader.read(&mut buf) {
                    Ok(1..) => {}
                    other => break other,
                }
            };
            (end, reads, started.elapsed())
        });
        thread::sleep(Duration::from_millis(100));
        drop(device);
        let (end, reads, _) =
            within_timeout("the end of the reads", move || reading.join().unwrap());
        assert!(matches!(end, Ok(0) | Err(_)));
        assert_eq!(
            reads, 1,
            "the first read after the device went was the last"
        );
    }

    #[test]
    fn resizing_does_nothing() {
        let (serial, _reader, _device) = pipe();
        assert!(serial.resize(Size::new(120, 40)).is_ok());
    }

    #[test]
    fn a_read_into_an_empty_buffer_is_zero_bytes_at_once() {
        let (_serial, mut reader, _device) = pipe();
        assert_eq!(reader.read(&mut []).unwrap(), 0);
    }

    #[test]
    fn the_port_is_closed_when_both_halves_are_gone() {
        let (serial, reader, device) = pipe();
        drop(serial);
        drop(reader);
        // With both halves gone the port is closed, and the device sees it.
        let seen = within_timeout("the port to be closed", move || {
            let mut device = device;
            device.read(&mut [0; 1])
        });
        assert!(matches!(seen, Ok(0) | Err(_)));
    }
}
