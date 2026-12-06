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

//! A trace read straight from the reader: the first malformed event stops
//! it, ahead of anything the analysis would say.

mod common;

use common::{header, thread, PID};
use ichnos_core::{analyze, summarize, AnalysisError, Config, Scope, TraceError};
use ichnos_kev::KevError;
use ichnos_kev::ThreadState::{Ready, Running};

#[test]
fn good_events_summarize_as_analyze_does() {
    let events = vec![
        thread(0, 0, PID, 2, Running, 10),
        thread(50, 0, PID, 2, Ready, 10),
    ];
    let config = Config::new(Scope::All, 0);
    let read = summarize(&header(), events.clone().into_iter().map(Ok), &config).unwrap();
    assert_eq!(read, analyze(&header(), events, &config).unwrap());
}

#[test]
fn a_malformed_event_wins_over_the_analysis_error() {
    let bad = KevError::Truncated {
        offset: 32,
        what: "slot",
    };
    let events = [Ok(thread(0, 0, PID, 2, Running, 10)), Err(bad)];
    let err = summarize(&header(), events, &Config::default()).unwrap_err();
    assert!(matches!(err, TraceError::Corrupt(_)), "{err:?}");
    assert!(err.to_string().starts_with("corrupt trace: "), "{err}");
    let none: [ichnos_kev::Result<_>; 0] = [];
    let err = summarize(&header(), none, &Config::default()).unwrap_err();
    assert!(matches!(
        err,
        TraceError::Analysis(AnalysisError::NoRunMarker { code: 1 })
    ));
}
