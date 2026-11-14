//! Reading an itch.io library: the owned keys of `GET /profile/owned-keys?page=N`, page by page.
//! The key is sent as `Authorization: Bearer`, never in the URL. See src-tauri/README.md "itch.io
//! and Xbox connectors".

use std::collections::HashSet;

use moth_core::itch::{add_page, parse_owned_keys, ItchGame, MAX_PAGES, STALL_PAGES};
use moth_core::stores::Store;

use crate::key_connector::KeyAuth;
use moth_core::i18n::Lang;
use crate::key_http::{client, get_json, ConnectorNet, Failure};
use crate::sync_control::Gate;

/// What the pages gave. `complete` is true only when an empty page ended the read: a read that hit
/// `MAX_PAGES`, stalled on repeated pages or met a page of another shape is partial, and a partial
/// list may add and update games but never removes any.
#[derive(Debug, Default)]
pub struct ItchRead {
    pub games: Vec<ItchGame>,
    /// Appids of owned keys whose title could not be read.
    pub unreadable: Vec<String>,
    pub complete: bool,
}

/// Every game the account owns, once each. `Ok(None)` when Cancel or a wipe stopped the read
/// between pages: nothing partial is kept. A read ends at an empty page; a page that adds nothing
/// new (a bundle and a purchase can repeat games) is skipped over, and only `STALL_PAGES` of them
/// in a row (the server ignored the page number) or `MAX_PAGES` end it early, as a partial read.
/// A first page that is not an owned-keys list is a failure, not an empty library.
pub fn read_library(lang: Lang, net: &ConnectorNet, auth: &KeyAuth, gate: &Gate) -> Result<Option<ItchRead>, String> {
    let http = client(net.timeout).map_err(|f| f.sentence(lang, Store::Itch))?;
    let (mut seen, mut seen_unreadable, mut stalled) = (HashSet::new(), HashSet::new(), 0);
    let mut read = ItchRead::default();
    for page in 1..=MAX_PAGES {
        if gate.check().is_err() {
            return Ok(None);
        }
        let body = get_json(&http, Store::Itch, &format!("{}/profile/owned-keys?page={page}", net.itch), auth.key()).map_err(|f| f.sentence(lang, Store::Itch))?;
        let Some(keys) = parse_owned_keys(&body) else {
            if page == 1 {
                return Err(Failure::Unreadable.sentence(lang, Store::Itch));
            }
            return Ok(Some(read));
        };
        if keys.keys == 0 {
            read.complete = true;
            return Ok(Some(read));
        }
        let new_unreadable = keys.unreadable.iter().filter(|id| seen_unreadable.insert((*id).clone())).count();
        read.unreadable.extend(keys.unreadable);
        if add_page(&mut seen, &mut read.games, keys.games) == 0 && new_unreadable == 0 {
            stalled += 1;
            if stalled >= STALL_PAGES {
                return Ok(Some(read));
            }
        } else {
            stalled = 0;
        }
    }
    Ok(Some(read))
}
