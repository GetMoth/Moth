//! Packing a device's own old chunks into a few large ones ("pieces"): the device's snapshot in the shared
//! place. A piece is an ordinary chunk (format 1) named by the range it replaces, holding what the local log
//! still has of that range after compaction. Which chunks are packed is decided here from names and sizes
//! only; reading the log, sealing and deleting files is the transport's (`src-tauri/src/repack.rs`).

/// How many bytes of events a piece holds at most when it is made of several chunks.
pub const PIECE_BYTES: u64 = 2 * 1024 * 1024;

/// A chunk whose newest own event is younger than this is left as it is, so a peer that syncs weekly never
/// has to read a piece again.
pub const SETTLE_MS: u64 = 7 * 86_400_000;

/// How many pieces one run writes at most; the rest waits for the next pass.
pub const MAX_PIECES_PER_RUN: usize = 8;

/// One own chunk of the region as the plan sees it: its range, the bytes of the events the local log still
/// holds in that range (one JSON line each), and the file's size when the transport knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listed {
    pub first: u64,
    pub last: u64,
    pub kept_bytes: u64,
    pub file_bytes: Option<u64>,
}

/// How far packing may reach: what the current code has exported, what the own-id check has compared with
/// the log, what the log holds, and the last seq before the first own event younger than `SETTLE_MS`.
pub fn limit(exported: u64, compared: u64, have: u64, settled: u64) -> u64 {
    exported.min(compared).min(have).min(settled)
}

/// The names that tile `1..=K` from seq 1, the widest name at each start that ends within `limit`, with `K` at
/// most `limit`. The first seq no such name starts at (a gap) ends the chain; names starting inside a taken name
/// are skipped (`inside` finds them). Repeated names (Drive keeps copies) count once.
pub fn chain(names: &[(u64, u64)], limit: u64) -> Vec<(u64, u64)> {
    let mut widest: std::collections::BTreeMap<u64, u64> = std::collections::BTreeMap::new();
    for &(first, last) in names.iter().filter(|(first, last)| *first >= 1 && first <= last && *last <= limit) {
        let end = widest.entry(first).or_insert(last);
        *end = (*end).max(last);
    }
    let mut out = Vec::new();
    let mut next = 1u64;
    for (first, last) in widest {
        if first < next {
            continue;
        }
        if first > next {
            break;
        }
        out.push((first, last));
        match last.checked_add(1) {
            Some(after) => next = after,
            None => break,
        }
    }
    out
}

/// The listed names that lie inside a wider name of `chain` (a piece whose replaced names were not all
/// removed), each with the chain name that covers it.
pub fn leftovers(names: &[(u64, u64)], chain: &[(u64, u64)]) -> Vec<((u64, u64), (u64, u64))> {
    let mut out: Vec<((u64, u64), (u64, u64))> = names
        .iter()
        .filter_map(|name| chain.iter().find(|wide| *wide != name && inside(*name, **wide)).map(|wide| (*name, *wide)))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether compaction left a chunk's file noticeably larger than what the log still holds of its range.
pub fn shrunk(chunk: &Listed) -> bool {
    chunk.file_bytes.is_some_and(|file| file > chunk.kept_bytes + chunk.kept_bytes / 4 + 4096)
}

/// A chunk big enough to stand as a piece and not shrunk: packing leaves it alone.
pub fn settled(chunk: &Listed) -> bool {
    chunk.kept_bytes >= PIECE_BYTES / 2 && !shrunk(chunk)
}

/// The pieces to write over `chain` (which must tile, as `chain` gives it), left to right. Settled chunks
/// stay; the others are grouped in order up to `PIECE_BYTES`; a group of two or more chunks, or one shrunk
/// chunk, becomes a piece named from its first chunk's start to its last chunk's end.
pub fn pieces(chain: &[Listed]) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    let mut group: Vec<&Listed> = Vec::new();
    let mut bytes = 0u64;
    let close = |group: &mut Vec<&Listed>, bytes: &mut u64, out: &mut Vec<(u64, u64)>| {
        let rewrite = group.len() >= 2 || group.first().is_some_and(|c| shrunk(c));
        if let (true, Some(first), Some(last)) = (rewrite, group.first(), group.last()) {
            out.push((first.first, last.last));
        }
        group.clear();
        *bytes = 0;
    };
    for chunk in chain {
        if settled(chunk) {
            close(&mut group, &mut bytes, &mut out);
            continue;
        }
        if !group.is_empty() && bytes.saturating_add(chunk.kept_bytes) > PIECE_BYTES {
            close(&mut group, &mut bytes, &mut out);
        }
        group.push(chunk);
        bytes = bytes.saturating_add(chunk.kept_bytes);
    }
    close(&mut group, &mut bytes, &mut out);
    out
}

/// Whether `name` lies wholly inside `piece`.
pub fn inside(name: (u64, u64), piece: (u64, u64)) -> bool {
    piece.0 <= name.0 && name.1 <= piece.1
}

#[cfg(test)]
mod tests {
    use super::*;

    const KB: u64 = 1024;

    fn small(first: u64, last: u64, kept: u64) -> Listed {
        Listed { first, last, kept_bytes: kept, file_bytes: Some(kept + 45) }
    }

    /// The names after the plan was carried out: each piece replaces the chain chunks inside it.
    fn apply(chain: &[Listed], plan: &[(u64, u64)]) -> Vec<Listed> {
        let mut out: Vec<Listed> = Vec::new();
        for chunk in chain {
            match plan.iter().find(|p| inside((chunk.first, chunk.last), **p)) {
                Some(piece) if out.last().is_some_and(|l| (l.first, l.last) == *piece) => {
                    let last = out.last_mut().unwrap();
                    last.kept_bytes += chunk.kept_bytes;
                    last.file_bytes = Some(last.kept_bytes + 45);
                }
                Some(piece) => out.push(Listed { first: piece.0, last: piece.1, kept_bytes: chunk.kept_bytes, file_bytes: Some(chunk.kept_bytes + 45) }),
                None => out.push(*chunk),
            }
        }
        out
    }

    fn tiles(chain: &[Listed]) -> bool {
        chain.windows(2).all(|w| w[0].last + 1 == w[1].first) && chain.first().is_none_or(|c| c.first == 1)
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % n
        }
    }

    fn random_chain(seed: u64) -> Vec<Listed> {
        let mut rng = Rng(seed);
        let mut out = Vec::new();
        let mut next = 1;
        for _ in 0..(1 + rng.next(400)) {
            let len = 1 + rng.next(30);
            let kept = match rng.next(20) {
                0 => 0,
                1 => PIECE_BYTES / 2 + rng.next(PIECE_BYTES * 3),
                _ => rng.next(40 * KB),
            };
            let file = match rng.next(6) {
                0 => None,
                1 => Some(kept * 2 + 8 * KB),
                _ => Some(kept + 45),
            };
            out.push(Listed { first: next, last: next + len - 1, kept_bytes: kept, file_bytes: file });
            next += len;
        }
        out
    }

    #[test]
    fn the_chain_tiles_from_one_widest_first_and_stops_at_a_gap() {
        assert_eq!(chain(&[(1, 10), (11, 20), (21, 30)], 30), [(1, 10), (11, 20), (21, 30)]);
        assert_eq!(chain(&[(1, 10), (11, 20), (21, 30)], 25), [(1, 10), (11, 20)]);
        assert_eq!(chain(&[(1, 10), (12, 20)], 99), [(1, 10)]);
        assert_eq!(chain(&[(2, 10)], 99), Vec::<(u64, u64)>::new());
        assert_eq!(chain(&[(1, 20), (1, 10), (11, 20), (11, 20)], 99), [(1, 20)]);
        assert_eq!(chain(&[(1, 5), (1, 3)], 4), [(1, 3)], "the widest name that ends within the limit");
        assert_eq!(chain(&[(1, 5), (6, u64::MAX)], u64::MAX), [(1, 5), (6, u64::MAX)]);
    }

    #[test]
    fn a_leftover_inside_a_piece_does_not_stop_the_chain_and_is_named_with_its_piece() {
        let names = [(1, 10), (1, 30), (31, 40), (41, 50)];
        assert_eq!(chain(&names, 99), [(1, 30), (31, 40), (41, 50)], "a removal that failed for (1, 10) used to end the chain there");
        assert_eq!(leftovers(&names, &chain(&names, 99)), [((1, 10), (1, 30))]);
        let middle = [(1, 30), (11, 20), (31, 40)];
        assert_eq!(chain(&middle, 99), [(1, 30), (31, 40)]);
        assert_eq!(leftovers(&middle, &chain(&middle, 99)), [((11, 20), (1, 30))]);
        assert!(leftovers(&[(1, 10), (11, 20)], &chain(&[(1, 10), (11, 20)], 99)).is_empty());
        assert!(leftovers(&[(1, 30), (1, 30)], &[(1, 30)]).is_empty(), "a copy of the same name is not a leftover");
        assert!(leftovers(&[(25, 35), (1, 30)], &[(1, 30)]).is_empty(), "a name reaching out of the piece is not inside it");
    }

    #[test]
    fn the_limit_is_the_lowest_of_its_bounds() {
        assert_eq!(limit(100, 80, 120, 90), 80);
        assert_eq!(limit(100, 200, 120, 0), 0);
    }

    #[test]
    fn small_chunks_are_grouped_up_to_a_piece_and_a_lone_one_is_left() {
        let chain: Vec<Listed> = (0..10).map(|n| small(n * 10 + 1, n * 10 + 10, 600 * KB)).collect();
        assert_eq!(pieces(&chain), [(1, 30), (31, 60), (61, 90)], "three per piece, the tenth stays alone");
        assert!(pieces(&[small(1, 10, 10 * KB)]).is_empty());
        assert!(pieces(&[]).is_empty());
    }

    #[test]
    fn a_settled_chunk_is_left_and_splits_the_groups_around_it() {
        let big = small(11, 500, PIECE_BYTES);
        let chain = [small(1, 5, KB), small(6, 10, KB), big, small(501, 502, KB), small(503, 510, KB)];
        assert_eq!(pieces(&chain), [(1, 10), (501, 510)]);
    }

    #[test]
    fn a_chunk_compaction_shrank_is_written_again_even_alone() {
        let shrank = Listed { first: 1, last: 900, kept_bytes: PIECE_BYTES, file_bytes: Some(PIECE_BYTES * 2) };
        assert!(shrunk(&shrank) && !settled(&shrank));
        assert_eq!(pieces(&[shrank]), [(1, 900)]);
        let fine = Listed { file_bytes: Some(PIECE_BYTES + 45), ..shrank };
        assert!(pieces(&[fine]).is_empty());
        let unknown = Listed { file_bytes: None, ..shrank };
        assert!(settled(&unknown) && pieces(&[unknown]).is_empty());
        let emptied = Listed { first: 1, last: 50, kept_bytes: 0, file_bytes: Some(20 * KB) };
        assert_eq!(pieces(&[emptied]), [(1, 50)], "a chunk whose events were all compacted becomes an empty piece");
    }

    #[test]
    fn a_plan_carried_out_leaves_nothing_more_to_do_and_the_names_still_tile() {
        for seed in 0..400 {
            let chain = random_chain(seed);
            let plan = pieces(&chain);
            for piece in &plan {
                let firsts = chain.iter().any(|c| c.first == piece.0);
                let lasts = chain.iter().any(|c| c.last == piece.1);
                assert!(firsts && lasts, "seed {seed}: a piece starts and ends on chunk boundaries");
                let bytes: u64 = chain.iter().filter(|c| inside((c.first, c.last), *piece)).map(|c| c.kept_bytes).sum();
                let members = chain.iter().filter(|c| inside((c.first, c.last), *piece)).count();
                assert!(bytes <= PIECE_BYTES || members == 1, "seed {seed}: a piece of several chunks stays within the size");
            }
            assert!(plan.windows(2).all(|w| w[0].1 < w[1].0), "seed {seed}: pieces do not overlap");
            let after = apply(&chain, &plan);
            assert!(tiles(&after), "seed {seed}");
            assert_eq!(after.last().map(|c| c.last), chain.last().map(|c| c.last), "seed {seed}: the end is kept");
            assert_eq!(after.iter().map(|c| c.kept_bytes).sum::<u64>(), chain.iter().map(|c| c.kept_bytes).sum::<u64>());
            assert!(pieces(&after).is_empty(), "seed {seed}: a second plan over the result is empty");
            assert!(after.len() <= chain.len());
        }
    }

    #[test]
    fn new_chunks_after_a_partial_piece_join_it_and_full_pieces_stay() {
        let mut chain: Vec<Listed> = (0..5).map(|n| small(n * 10 + 1, n * 10 + 10, 150 * KB)).collect();
        chain = apply(&chain, &pieces(&chain));
        assert_eq!(chain.len(), 1);
        for n in 5..12 {
            chain.push(small(n * 10 + 1, n * 10 + 10, 150 * KB));
        }
        let plan = pieces(&chain);
        assert_eq!(plan[0].0, 1, "the partial piece is packed again with the new chunks");
        chain = apply(&chain, &plan);
        assert!(pieces(&chain).is_empty());
        assert!(settled(&chain[0]));
        chain.push(small(121, 130, 150 * KB));
        chain.push(small(131, 140, 150 * KB));
        assert!(pieces(&chain).iter().all(|p| p.0 > chain[0].last), "a full piece is not written again");
    }
}
