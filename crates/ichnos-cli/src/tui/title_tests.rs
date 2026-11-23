// Copyright (c) 2026, Prabal Patra. All rights reserved.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! The title card's data and wipe.

use super::*;
use crate::tui::timeline::ORANGE;

fn title() -> Title {
    Title::load().unwrap()
}

#[test]
fn the_title_decodes() {
    let t = title();
    assert_eq!((t.width, t.height), (82, 10));
}

#[test]
fn malformed_data_is_refused() {
    assert!(Title::decode("").is_none());
    assert!(Title::decode("2 1\nffffff\nab\n0.\n..\n").is_some());
    // a short row, a palette index out of range, a missing layer
    assert!(Title::decode("2 1\nffffff\na\n0.\n..\n").is_none());
    assert!(Title::decode("2 1\nffffff\nab\n7.\n..\n").is_none());
    assert!(Title::decode("2 1\nffffff\nab\n0.\n").is_none());
}

#[test]
fn the_wipe_runs_left_to_right_and_ends_whole() {
    let t = title();
    let right = |frame| t.cells(frame).map(|c| c.x).max().unwrap();
    assert!(
        right(0) < t.width / 4,
        "the first frame shows only the left edge"
    );
    assert!(right(REVEAL / 2) < right(REVEAL - 1));
    let all = t.cells(u32::MAX).count();
    assert_eq!(
        t.cells(REVEAL - 1).count(),
        all,
        "the last wipe frame shows it all"
    );
}
#[test]
fn the_shadow_is_the_notch_orange_and_the_letters_steel() {
    let t = title();
    let orange = t
        .cells(u32::MAX)
        .filter(|c| c.color == Some(ORANGE))
        .count();
    let steel = t
        .cells(u32::MAX)
        .filter(|c| c.color == Some(Color::Rgb(0x4a, 0x65, 0x74)))
        .count();
    assert!(orange > 20 && steel > orange);
}
