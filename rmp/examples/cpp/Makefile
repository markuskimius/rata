# Builds monitor_status, the first program of
# docs/develop/cpp/getting-started.md, with pkg-config: `make` links the
# shared library, with an rpath so the program finds it when it runs;
# `make RATA_PKG=rata_static` links the static one.
RATA_PKG = rata
CXXFLAGS += -std=c++17 $(shell pkg-config --cflags $(RATA_PKG))
LDFLAGS  += -Wl,-rpath,$(shell pkg-config --variable=libdir $(RATA_PKG))
LDLIBS   += $(shell pkg-config --libs $(RATA_PKG))

monitor_status: monitor_status.cpp
