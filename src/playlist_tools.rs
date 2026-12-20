//! Ordering and duplicate clean-up for editable playlists.
//!
//! Spotify moves one entry per request, so the helpers here turn a desired
//! order into the shortest set of moves they can and leave the requests to
//! [`crate::api::client::ApiClient`].

use crate::api::models::PlayableItem;

/// The order a playlist can be rewritten into from its More menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaylistSort {
    Title,
    Artist,
    Album,
    Duration,
}

impl PlaylistSort {
    fn key(self, item: &PlayableItem) -> String {
        match self {
            Self::Title => item.name().to_lowercase(),
            Self::Artist => item.subtitle().to_lowercase(),
            Self::Album => match item {
                PlayableItem::Track(track) => track
                    .album
                    .as_ref()
                    .map(|album| album.name.to_lowercase())
                    .unwrap_or_default(),
                PlayableItem::Episode(episode) => episode
                    .show
                    .as_ref()
                    .map(|show| show.name.to_lowercase())
                    .unwrap_or_default(),
            },
            Self::Duration => String::new(),
        }
    }
}

/// The moves that put `items` in `sort`'s order, each as the current index
/// to move and the index to insert it before, as Spotify's reorder endpoint
/// takes them.
///
/// `items` is the playlist in its current order, with an empty slot for an
/// entry Spotify no longer resolves. Empty slots sort first, so unavailable
/// songs gather at the top rather than splitting the order.
pub fn sort_moves(items: &[Option<PlayableItem>], sort: PlaylistSort) -> Vec<(u32, u32)> {
    let mut desired: Vec<usize> = (0..items.len()).collect();
    desired.sort_by(|&left, &right| {
        compare(items[left].as_ref(), items[right].as_ref(), sort).then_with(|| left.cmp(&right))
    });
    let mut current: Vec<usize> = (0..items.len()).collect();
    let mut moves = Vec::new();
    for (target, wanted) in desired.into_iter().enumerate() {
        if current[target] == wanted {
            continue;
        }
        let Some(from) = current.iter().position(|entry| *entry == wanted) else {
            continue;
        };
        let insert_before = if from < target { target + 1 } else { target };
        moves.push((from as u32, insert_before as u32));
        let moved = current.remove(from);
        current.insert(target, moved);
    }
    moves
}

fn compare(
    left: Option<&PlayableItem>,
    right: Option<&PlayableItem>,
    sort: PlaylistSort,
) -> std::cmp::Ordering {
    match (left, right) {
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        (Some(left), Some(right)) => {
            if sort == PlaylistSort::Duration {
                left.duration_ms().cmp(&right.duration_ms())
            } else {
                sort.key(left).cmp(&sort.key(right))
            }
        }
    }
}

/// Every playable URI in `items`, in order, ready to add to another
/// playlist. Empty slots are skipped.
pub fn playable_uris(items: &[Option<PlayableItem>]) -> Vec<String> {
    items
        .iter()
        .flatten()
        .map(|item| item.uri().to_string())
        .filter(|uri| !uri.is_empty())
        .collect()
}

/// Duplicate entries in the order they can be removed: highest position
/// first, paired with the URI at that position. Removing positions from the
/// top down means a batch never shifts a position still to be removed.
/// `items` is the playlist in server order.
pub fn duplicate_removals(items: &[Option<PlayableItem>]) -> Vec<(u32, String)> {
    let mut seen = std::collections::HashSet::new();
    let mut removals = Vec::new();
    for (position, item) in items.iter().enumerate() {
        let Some(item) = item else { continue };
        let uri = item.uri();
        if uri.is_empty() {
            continue;
        }
        if !seen.insert(uri.to_string()) {
            removals.push((position as u32, uri.to_string()));
        }
    }
    removals.sort_unstable_by_key(|left| std::cmp::Reverse(left.0));
    removals
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::models::Track;

    fn track(name: &str, artist: &str, album: &str, duration: u32) -> PlayableItem {
        PlayableItem::Track(Track {
            name: name.to_string(),
            uri: format!("spotify:track:{}", name.to_lowercase().replace(' ', "-")),
            duration_ms: duration,
            artists: vec![crate::api::models::ArtistRef {
                name: artist.to_string(),
                ..Default::default()
            }],
            album: Some(crate::api::models::Album {
                name: album.to_string(),
                ..Default::default()
            }),
            ..Default::default()
        })
    }

    fn apply(items: &mut Vec<Option<PlayableItem>>, moves: &[(u32, u32)]) {
        for &(from, insert_before) in moves {
            let moved = items.remove(from as usize);
            let at = if from < insert_before {
                insert_before as usize - 1
            } else {
                insert_before as usize
            };
            items.insert(at, moved);
        }
    }

    fn names(items: &[Option<PlayableItem>]) -> Vec<&str> {
        items
            .iter()
            .map(|item| item.as_ref().map_or("", PlayableItem::name))
            .collect()
    }

    #[test]
    fn sorting_moves_apply_to_the_wanted_order() {
        let mut items = vec![
            Some(track("C", "One", "First", 300)),
            None,
            Some(track("A", "Two", "Second", 100)),
            Some(track("B", "Three", "Third", 200)),
        ];
        let moves = sort_moves(&items, PlaylistSort::Title);
        apply(&mut items, &moves);
        assert_eq!(names(&items), ["", "A", "B", "C"]);
    }

    #[test]
    fn sorting_by_artist_and_duration_uses_their_keys() {
        let mut items = vec![
            Some(track("One", "Zed", "First", 300)),
            Some(track("Two", "Amy", "Second", 100)),
            Some(track("Three", "Amy", "Third", 200)),
        ];
        let moves = sort_moves(&items, PlaylistSort::Artist);
        apply(&mut items, &moves);
        assert_eq!(names(&items), ["Two", "Three", "One"]);

        let moves = sort_moves(&items, PlaylistSort::Duration);
        apply(&mut items, &moves);
        assert_eq!(names(&items), ["Two", "Three", "One"]);
    }

    #[test]
    fn an_order_already_sorted_needs_no_moves() {
        let items = vec![
            Some(track("A", "One", "First", 100)),
            Some(track("B", "Two", "Second", 200)),
        ];
        assert!(sort_moves(&items, PlaylistSort::Title).is_empty());
    }

    #[test]
    fn duplicates_keep_the_first_copy_and_list_the_rest_highest_first() {
        let items = vec![
            Some(track("A", "One", "First", 100)),
            Some(track("B", "Two", "Second", 200)),
            Some(track("A", "One", "First", 100)),
            None,
            Some(track("A", "One", "First", 100)),
        ];
        let removals = duplicate_removals(&items);
        assert_eq!(
            removals,
            vec![
                (4, "spotify:track:a".to_string()),
                (2, "spotify:track:a".to_string()),
            ]
        );
    }

    #[test]
    fn duplicate_removals_interleave_uris_by_position() {
        let items = vec![
            Some(track("A", "One", "First", 100)),
            Some(track("A", "One", "First", 100)),
            Some(track("B", "Two", "Second", 200)),
            Some(track("B", "Two", "Second", 200)),
            Some(track("A", "One", "First", 100)),
        ];
        let removals = duplicate_removals(&items);
        assert_eq!(
            removals,
            vec![
                (4, "spotify:track:a".to_string()),
                (3, "spotify:track:b".to_string()),
                (1, "spotify:track:a".to_string()),
            ]
        );
    }

    #[test]
    fn duplicate_removals_in_batches_leave_the_first_copies() {
        let items = vec![
            Some(track("A", "One", "First", 100)),
            Some(track("A", "One", "First", 100)),
            Some(track("B", "Two", "Second", 200)),
            Some(track("B", "Two", "Second", 200)),
            Some(track("A", "One", "First", 100)),
            Some(track("C", "Three", "Third", 300)),
            Some(track("C", "Three", "Third", 300)),
        ];
        let removals = duplicate_removals(&items);
        for batch in [1usize, 2, 3, 100] {
            let mut current = items.clone();
            for chunk in removals.chunks(batch) {
                let mut positions: Vec<u32> = chunk.iter().map(|(at, _)| *at).collect();
                positions.sort_unstable();
                for position in positions.into_iter().rev() {
                    current.remove(position as usize);
                }
            }
            assert_eq!(names(&current), ["A", "B", "C"], "batch size {batch}");
        }
    }

    #[test]
    fn playable_uris_skip_empty_slots() {
        let items = vec![
            None,
            Some(track("A", "One", "First", 100)),
            Some(track("B", "Two", "Second", 200)),
        ];
        assert_eq!(
            playable_uris(&items),
            ["spotify:track:a", "spotify:track:b"]
        );
    }
}
