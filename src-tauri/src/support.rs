use crate::ipc::IpcResult;
use moth_core::support;

/// Opens the one support address in the browser. The page sends nothing; the address is the constant in `moth_core::support`.
#[tauri::command(async)]
pub fn open_support_link() -> IpcResult<()> {
    let url = support::link().ok_or_else(|| "There is no support link yet.".to_string())?;
    Ok(crate::outer_env::open_url(url)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_no_address_set_nothing_opens() {
        assert!(open_support_link().is_err());
    }
}
