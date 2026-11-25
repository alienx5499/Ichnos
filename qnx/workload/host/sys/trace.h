/*
 * Copyright (c) 2026, Prabal Patra. All rights reserved.
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

// Lint-only stand-in for the QNX <sys/trace.h>.
#pragma once

#define _NTO_TRACE_INSERTSUSEREVENT  1
#define _NTO_TRACE_INSERTUSRSTREVENT 2

int TraceEvent(int mode, ...);
