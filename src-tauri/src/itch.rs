//! Reading an itch.io library: the owned keys of `GET /profile/owned-keys?page=N`, page by page.
//! The key is sent as `Authorization: Bearer`, never in the URL. See src-tauri/README.md "itch.io
//! and Xbox connectors".

use std::collections::HashSet;

use moth_core::itch::{add_page, parse_owned_keys, ItchGame, MAX_PAGES, STALL_PAGES};
use moth_core::store_answer::{itch_owned_keys, Unread};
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
    /// Each game's cover address, for the cover cache (`connector_art`).
    pub images: Vec<(String, String)>,
}

/// Every game the account owns, once each. `Ok(None)` when Cancel or a wipe stopped the read
/// between pages: nothing partial is kept. A read ends at an empty page; a page that adds nothing
/// new (a bundle and a purchase can repeat games) is skipped over, and only `STALL_PAGES` of them
/// in a row (the server ignored the page number) or `MAX_PAGES` end it early, as a partial read.
/// A first page that is not an owned-keys list is a failure, not an empty library.
pub fn read_library(lang: Lang, net: &ConnectorNet, auth: &KeyAuth, gate: &Gate) -> anyhow::Result<Option<ItchRead>> {
    // A changed answer keeps the localized sentence it always had; only the error's type classifies it.
    let fail = |f: Failure| {
        let text = f.sentence(lang, Store::Itch);
        if f == Failure::Unreadable { crate::store_unreadable::error(text) } else { anyhow::anyhow!(text) }
    };
    let http = client(net.timeout).map_err(fail)?;
    let (mut seen, mut seen_unreadable, mut stalled) = (HashSet::new(), HashSet::new(), 0);
    let mut read = ItchRead::default();
    for page in 1..=MAX_PAGES {
        if gate.check().is_err() {
            return Ok(None);
        }
        let body = get_json(&http, Store::Itch, &format!("{}/profile/owned-keys?page={page}", net.itch), auth.key()).map_err(fail)?;
        let keys = if page == 1 {
            itch_owned_keys(&body).map_err(|u| if matches!(u, Unread::Changed(..)) { fail(Failure::Unreadable) } else { crate::store_unreadable::from_answer(u) })?
        } else {
            let Some(keys) = parse_owned_keys(&body) else { return Ok(Some(read)) };
            keys
        };
        if keys.keys == 0 {
            read.complete = true;
            return Ok(Some(read));
        }
        let new_unreadable = keys.unreadable.iter().filter(|id| seen_unreadable.insert((*id).clone())).count();
        read.unreadable.extend(keys.unreadable);
        read.images.extend(keys.images);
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
