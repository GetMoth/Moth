//! Pairing two devices (v22 request 03). Pure: codes, offers, the key exchange, the merge preview and every sentence.
//! See `README.md` for the protocol and the attacker model.

pub mod code;
pub mod exchange;
pub mod folder;
pub mod offer;
pub mod preview;
pub mod proof;
pub mod view;

pub use code::{display, generate, normalise, parse_scan, qr_payload, typed_address, Scan, CODE_LEN};
pub use exchange::{start, Channel, Message, Pake, PairError, Role, SeededRng, PAIR_PROTOCOL};
pub use offer::{countdown, Offer, OfferRefusal, MAX_WRONG_TRIES, OFFER_TTL_SECS};
pub use proof::{nonce_hex, Transcript, PROOF_NONCE_LEN};
pub use preview::{choose_giver, device_name, merge_preview, numbered, Counts, DeviceKind, MergePreview};
pub use view::{folder_view, pairing_copy, view, FolderTrouble, PairingCopy, PairingStep, PairingView, ViewInput};
