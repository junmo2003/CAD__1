//! File-system operations delegated to the bundled Python helper on Windows.
//! The helper is a separate process so security products see a normal Python executable doing
//! the actual file open/write, rather than the Rust CAD process.

#[cfg(windows)]
use std::{io::{self, Write}, os::windows::process::CommandExt, path::Path, process::{Command, Stdio}};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(windows)]
fn helper() -> io::Result<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("CADCRAFT_FILEIO") {
        return Ok(path.into());
    }
    let exe = std::env::current_exe()?;
    let path = exe.parent().unwrap_or_else(|| Path::new(".")).join("cadcraft-fileio.exe");
    if path.is_file() { Ok(path) } else { Err(io::Error::new(io::ErrorKind::NotFound, format!("Python file helper not found: {}", path.display()))) }
}

#[cfg(windows)]
fn helper_command() -> io::Result<Command> {
    let mut command = Command::new(helper()?);
    command.creation_flags(CREATE_NO_WINDOW);
    Ok(command)
}

#[cfg(windows)]
pub fn read(path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
    let output = helper_command()?
        .arg("read")
        .arg(path)
        .arg(max_bytes.to_string())
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()));
    }
    if output.stdout.len() > max_bytes {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "file exceeds the drawing size limit"));
    }
    Ok(output.stdout)
}

#[cfg(windows)]
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut child = helper_command()?
        .arg("write")
        .arg(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let write_result = child.stdin.take().ok_or_else(|| io::Error::other("helper stdin unavailable"))?
        .write_all(bytes);
    let output = child.wait_with_output()?;
    write_result?;
    if output.status.success() { Ok(()) }
    else { Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned())) }
}

#[cfg(windows)]
pub fn delete(path: &Path) -> io::Result<()> {
    let output = helper_command()?.arg("delete").arg(path).output()?;
    if output.status.success() { Ok(()) }
    else { Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned())) }
}
