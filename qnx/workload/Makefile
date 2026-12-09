#
# Copyright (c) 2026, Prabal Patra. All rights reserved.
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
#

# Entry point of the build. recurse.mk walks nto/, then aarch64/, then le/, whose
# Makefile pulls in common.mk (the flags) and leaves nto/aarch64/le/ichnos-demo.
LIST=OS

# `make lint` runs on a host without the SDP: host/ stands in for the QNX-only headers,
# so it checks names, warnings and clang-tidy rules, not the real QNX declarations.
ifeq ($(MAKECMDGOALS),lint)
HOST_CXX   := clang++
CLANG_TIDY := clang-tidy
HOST_FLAGS := -std=c++20 -isystem host
WARNINGS   := -Wall -Wextra -Wshadow -Werror
SRCS       := src/main.cpp

lint:
	$(HOST_CXX) $(HOST_FLAGS) $(WARNINGS) -fsyntax-only $(SRCS)
	$(CLANG_TIDY) --quiet --header-filter='src/.*' $(SRCS) -- $(HOST_FLAGS)

.PHONY: lint
else
ifndef QNX_TARGET
$(error No QNX_TARGET in this shell: run source ~/qnx800/qnxsdp-env.sh (or your own SDP copy of it), then make again)
endif
include recurse.mk
endif
