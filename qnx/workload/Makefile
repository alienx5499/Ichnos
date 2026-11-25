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

# Build inside the qnx-build container after sourcing qnxsdp-env.sh.
# A plain Makefile, not QNX recursive make with a .use file: it builds one demo binary.
CXX      := q++
WARNINGS := -Wall -Wextra -Wshadow -Werror
CXXFLAGS := -Vgcc_ntoaarch64le -std=c++20 -D_QNX_SOURCE -D_FORTIFY_SOURCE=2 -O2 $(WARNINGS)
OUT      := build/ichnos-demo
SRCS     := src/main.cpp
HDRS     := $(wildcard src/*.hpp)

# `make lint` runs on a host without the SDP: host/ stands in for the QNX-only headers,
# so it checks names, warnings and clang-tidy rules, not the real QNX declarations.
HOST_CXX   := clang++
CLANG_TIDY := clang-tidy
HOST_FLAGS := -std=c++20 -isystem host

all: $(OUT)

$(OUT): $(SRCS) $(HDRS)
	@mkdir -p $(dir $@)
	$(CXX) $(CXXFLAGS) -o $@ $(SRCS)

lint:
	$(HOST_CXX) $(HOST_FLAGS) $(WARNINGS) -fsyntax-only $(SRCS)
	$(CLANG_TIDY) --quiet --header-filter='src/.*' $(SRCS) -- $(HOST_FLAGS)

clean:
	rm -rf build

.PHONY: all lint clean
