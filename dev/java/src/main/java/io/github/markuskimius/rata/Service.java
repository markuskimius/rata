package io.github.markuskimius.rata;

import java.util.List;
import java.util.Optional;
import java.util.OptionalInt;

/**
 * A service rata runs, from {@code service.toml}: the settings a program is
 * likely to need.
 *
 * @param name its name
 * @param description its description, if it has one
 * @param start its start command, split into arguments, with {@code ${RATA}}
 *     expanded
 * @param port its RMP port, if it has one
 * @param explicitStart whether it starts only when named ({@code explicit_start})
 * @param explicitStop whether it stops only when named ({@code explicit_stop})
 */
public record Service(String name, Optional<String> description, List<String> start, OptionalInt port, boolean explicitStart,
        boolean explicitStop) {
    public Service {
        start = List.copyOf(start);
    }
}
