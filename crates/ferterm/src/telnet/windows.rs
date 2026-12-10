//! What Windows needs to end a read on a socket.
//!
//! Shutting a socket down does not end a read that is already waiting on it
//! for the server to send something: the read stays where it is, for as long
//! as the server says nothing. The calls that are waiting have to be
//! cancelled, which is what [`interrupt`] does.

use std::io;
use std::net::TcpStream;
use std::os::windows::io::AsRawSocket;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::IO::CancelIoEx;

/// The code of the error that a call that was cancelled fails with: "a blocking
/// operation was interrupted" (`WSAEINTR`). It is not among those that the
/// standard library has a kind for.
const INTERRUPTED: i32 = 10004;

/// Makes every read and write that is waiting on `socket`, whichever thread it
/// is on, end with an error. A call that is begun afterwards is not affected,
/// so this is for after the socket has been shut down, which makes those fail
/// on their own.
pub(super) fn interrupt(socket: &TcpStream) {
    // SAFETY: the socket is valid for as long as the reference lives. A socket
    // is a handle, and a null OVERLAPPED selects every operation pending on it.
    unsafe { CancelIoEx(socket.as_raw_socket() as HANDLE, std::ptr::null()) };
}

/// Whether `err` is what a call fails with when [`interrupt`] has cancelled it.
pub(super) fn was_interrupted(err: &io::Error) -> bool {
    err.raw_os_error() == Some(INTERRUPTED)
}
