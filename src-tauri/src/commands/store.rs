use crate::ipc::{IpcError, IpcResult};

use crate::wiping::Wiping;
use tauri::State;



use super::*;

/// Where the store's own sign-in page lives.
#[derive(Debug, serde::Serialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
pub struct StoreLoginUrl {
    pub url: String,
}

fn login_url(store: &str) -> Result<String, IpcError> {
    match store {
        "gog" => Ok(crate::fetch::gog_login_url()),
        "epic" => Ok(crate::fetch::epic_login_url()),
        _ => Err(IpcError::invalid("Only GOG and Epic need a login address.")),
    }
}

#[tauri::command(async)]
pub fn get_store_login_url(store: String) -> IpcResult<StoreLoginUrl> {
    Ok(StoreLoginUrl { url: login_url(&store)? })
}

#[tauri::command(async)]
pub fn open_store_login(store: String) -> IpcResult<()> {
    Ok(crate::outer_env::open_url(&login_url(&store)?)?)
}

#[tauri::command]
pub async fn connect_store(state: State<'_, AppState>, wiping: State<'_, Wiping>, store: String, code: String) -> IpcResult<()> {
    wiping.check()?;
    let data_dir = state.data_dir.clone();
    let flag = wiping.inner().clone();
    let conn = state.open_read()?;
    let off = crate::repo::connector_off(&conn, &store).then(|| crate::repo::language(&conn));
    drop(conn);
    tauri::async_runtime::spawn_blocking(move || connect_store_now(&data_dir, &flag, &store, &code, off))
        .await
        .map_err(|e| e.to_string())??;
    Ok(())
}

/// `off` is the person's language while the store's switch is off, none while it is on.
fn connect_store_now(data_dir: &std::path::Path, wiping: &Wiping, store: &str, code: &str, off: Option<moth_core::i18n::Lang>) -> Result<(), String> {
    wiping.check()?;
    match store {
        "gog" | "epic" if off.is_some() => Err(moth_core::unofficial::turned_off_message(off.unwrap_or_default(), if store == "gog" { "GOG" } else { "Epic" })),
        "gog" => crate::fetch::gog_login(data_dir, code, wiping).map_err(|e| e.to_string()),
        "epic" => crate::fetch::epic_login(data_dir, code, wiping).map_err(|e| e.to_string()),
        _ => Err("only gog/epic use this flow".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_store_refuses_while_the_data_is_being_deleted() {
        let wiping = Wiping::default();
        wiping.begin();
        let err = connect_store_now(std::path::Path::new("/nonexistent"), &wiping, "gog", "abc", None).unwrap_err();
        assert!(err.contains("deleting"), "{err}");
    }
}
