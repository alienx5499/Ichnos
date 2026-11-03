# Build inside the qnx-build container after sourcing qnxsdp-env.sh.
CXX      := q++
CXXFLAGS := -Vgcc_ntoaarch64le -std=c++20 -D_QNX_SOURCE -O2 -Wall -Wextra -Werror
OUT      := build/ichnos-demo
SRCS     := src/main.cpp
HDRS     := $(wildcard src/*.hpp)

all: $(OUT)

$(OUT): $(SRCS) $(HDRS)
	@mkdir -p $(dir $@)
	$(CXX) $(CXXFLAGS) -o $@ $(SRCS)

clean:
	rm -rf build

.PHONY: all clean
