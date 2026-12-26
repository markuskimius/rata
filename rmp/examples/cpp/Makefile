# Builds monitor_status, the first program of
# docs/develop/cpp/getting-started.md, with pkg-config: `make` links the
# shared library, with an rpath so the program finds it when it runs;
# `make RATA_RMP=rata_rmp_static` links the static one.
RATA_RMP = rata_rmp
CXXFLAGS += -std=c++17 $(shell pkg-config --cflags $(RATA_RMP))
LDFLAGS  += -Wl,-rpath,$(shell pkg-config --variable=libdir $(RATA_RMP))
LDLIBS   += $(shell pkg-config --libs $(RATA_RMP))

monitor_status: monitor_status.cpp
