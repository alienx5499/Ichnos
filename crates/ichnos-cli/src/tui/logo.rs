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

//! The shared splash frames in terminal colours, with a new paw fill on
//! every run.

pub use ichnos_report::splash::logo::{Logo, Splash, FRAME_MS, INTRO, TEXT};
use ichnos_report::splash::Rgb;
use ratatui::style::Color;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;

pub fn color(rgb: Rgb) -> Color {
    Color::Rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// A logo whose fill glyphs differ on every run.
pub trait Scramble {
    fn scrambled(self) -> Self;
}

impl Scramble for Logo {
    /// The fill glyphs picked by a new random seed, so no two starts match.
    fn scrambled(self) -> Self {
        self.seeded(RandomState::new().hash_one(0u8))
    }
}
