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

//! The words, tables and trace loading behind `ichnos`, shared by the
//! binary and the browser playground. Only `load` touches files.
#![forbid(unsafe_code)]

pub mod cards;
pub mod describe;
pub mod doc;
pub mod gate;
pub mod load;
pub mod report;
pub mod report_ipc;
pub mod report_waits;
pub mod splash;
#[cfg(test)]
mod test_summary;
pub mod units;
