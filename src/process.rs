use std::ffi::c_void;
use std::mem::size_of;
 
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, CloseHandle, GetLastError};
use windows_sys::Win32::System::Memory::{
    VirtualProtectEx, VirtualAllocEx, VirtualFreeEx, PAGE_EXECUTE_READWRITE,
    PAGE_PROTECTION_FLAGS, MEM_COMMIT, MEM_RESERVE, MEM_RELEASE,
};
 
use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW,
    MODULEENTRY32W, PROCESSENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, CreateRemoteThread, WaitForSingleObject, INFINITE,
    PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ,
    PROCESS_VM_WRITE,
};

/// Convert a null-terminated UTF-16 buffer into a normal Rust String
fn wide_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0)
        .unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Find the PID of the first process whose exe filename matches `name`
/// (case-insensitive). In this case "Patrician3.exe"
pub fn find_pid_by_name(name: &str) -> Option<u32> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }

        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;

        let mut found = None;

        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let exe_name = wide_to_string(&entry.szExeFile);
                if exe_name.eq_ignore_ascii_case(name) {
                    found = Some(entry.th32ProcessID);
                    break;
                }
                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snapshot);
        found
    }
}

/// Find the base load address of a module inside a given process
pub fn find_module_base(pid: u32, module_name: &str) -> Option<usize> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }

        let mut entry: MODULEENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<MODULEENTRY32W>() as u32;

        let mut found = None;
        if Module32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let mod_name = wide_to_string(&entry.szModule);
                if mod_name.eq_ignore_ascii_case(module_name) {
                    found = Some(entry.modBaseAddr as usize);
                    break;
                }
                if Module32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snapshot);
        found
    }
}

/// Process handle wrapper
pub struct ProcessHandle {
    handle: HANDLE,
    pub pid: u32,
    pub module_base: usize, // Base of the main process module
}

impl ProcessHandle {
    /// Open a process by name
    pub fn open(process_name: &str) -> Result<Self, String> {
        let pid = find_pid_by_name(process_name)
            .ok_or_else(|| format!("process '{process_name}' not found."))?;

        let module_base = find_module_base(pid, process_name)
            .ok_or_else(|| "found the process but not its main module".to_string())?;

        let access = PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_VM_OPERATION
            | PROCESS_QUERY_INFORMATION;

        let handle = unsafe { OpenProcess(access, 0, pid) };
        if handle.is_null() {
            return Err(format!(
                "OpenProcess failed for pid {pid} (try running this tool as Administrator)"
            ));
        }
        Ok(ProcessHandle { handle, pid, module_base })
    }

    /// Read a data of type T from the target process at `addr`
    pub fn read<T: Copy>(&self, addr: usize) -> Option<T> {
        let mut buf: T = unsafe { std::mem::zeroed() };
        let mut bytes_read: usize = 0;
        let ok = unsafe {
            ReadProcessMemory(
                self.handle,
                addr as *const c_void,
                &mut buf as *mut T as *mut c_void,
                size_of::<T>(),
                &mut bytes_read,
            )
        };
        if ok != 0 && bytes_read == size_of::<T>() {
            Some(buf)
        } else {
            None
        }
    }

    pub fn read_bytes(&self, addr: usize, len: usize) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; len];
        let mut bytes_read: usize = 0;
        let ok = unsafe {
            ReadProcessMemory(
                self.handle,
                addr as *const c_void,
                buf.as_mut_ptr() as *mut c_void,
                len,
                &mut bytes_read,
            )
        };
        if ok != 0 && bytes_read == len {
            Some(buf)
        } else {
            None
        }
    }

    /// Write a data of type T to the target process at `addr`
    pub fn write<T: Copy>(&self, addr: usize, value: T) -> bool {
        let mut old_protect: PAGE_PROTECTION_FLAGS = 0;
        let region_size = size_of::<T>();

        let protect_ok = unsafe {
            VirtualProtectEx(
                self.handle,
                addr as *const c_void,
                region_size,
                PAGE_EXECUTE_READWRITE,
                &mut old_protect,
            )
        };
        if protect_ok == 0 {
            return false; // Couldn't even change protection
        }

        let mut bytes_written: usize = 0;
        let write_ok = unsafe {
            WriteProcessMemory(
                self.handle,
                addr as *const c_void,
                &value as *const T as *const c_void,
                region_size,
                &mut bytes_written,
            )
        };

        // Restore original protection regardless of write result
        let mut restored: PAGE_PROTECTION_FLAGS = 0;
        unsafe {
            VirtualProtectEx(self.handle, addr as *const c_void,
                region_size, old_protect, &mut restored);
        }

        write_ok != 0 && bytes_written == size_of::<T>()
    } 


    /// Write a raw byte slice
    pub fn write_bytes(&self, addr: usize, bytes: &[u8]) -> bool {
        let mut bytes_written: usize = 0;
        let ok = unsafe {
            WriteProcessMemory(
                self.handle,
                addr as *const c_void,
                bytes.as_ptr() as *const c_void,
                bytes.len(),
                &mut bytes_written,
            )
        };
        ok != 0 && bytes_written == bytes.len()
    }
 
    /// Allocate `size` bytes inside the target process with the given page
    /// protection (e.g. PAGE_EXECUTE_READWRITE)
    pub fn alloc(&self, size: usize, protect: u32) -> Option<usize> {
        let addr = unsafe {
            VirtualAllocEx(
                self.handle,
                std::ptr::null_mut(),
                size,
                MEM_COMMIT | MEM_RESERVE,
                protect,
            )
        };
        if addr.is_null() { None } else { Some(addr as usize) }
    }
 
    /// Free memory previously returned by `alloc`.
    pub fn free(&self, addr: usize) -> bool {
        unsafe {
            VirtualFreeEx(self.handle, addr as *mut c_void, 0, MEM_RELEASE) != 0
        }
    }
 
    /// Start a new thread inside the target process, beginning execution at
    /// `start_addr`
    pub fn run_remote_thread(&self, start_addr: usize, param_addr: usize,
        timeout_ms: Option<u32>) -> bool {
        let start_routine: unsafe extern "system" fn(*mut c_void) -> u32 =
            unsafe { std::mem::transmute(start_addr) };
 
        let mut thread_id: u32 = 0;
        let thread = unsafe {
            CreateRemoteThread(
                self.handle,
                std::ptr::null(),
                0,
                Some(start_routine),
                param_addr as *const c_void,
                0,
                &mut thread_id,
            )
        };
        if thread.is_null() {
            return false;
        }
 
        let timeout = timeout_ms.unwrap_or(INFINITE);
        unsafe {
            WaitForSingleObject(thread, timeout);
            CloseHandle(thread);
        }
        true
    }
 
    pub fn last_error(&self) -> u32 {
        unsafe { GetLastError() }
    }
}

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}



