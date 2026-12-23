package io.github.markuskimius.rata.rmp;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/** A rata install's RMP settings: work/cfg/rmp.json, written by
 * {@code rata install}. */
final class RmpJson {
    final Map<String, Object> root;
    final Map<String, Object> service;

    private RmpJson(Map<String, Object> root, Map<String, Object> service) {
        this.root = root;
        this.service = service;
    }

    /** One service's entry: an exact name, or the only one matching when
     * case is ignored. {@code rata} null means {@code $RATA}. */
    static RmpJson find(String name, String rata) {
        if (rata == null) rata = System.getenv("RATA");
        if (rata == null || rata.isEmpty()) throw new RmpException("invalid_argument", "RATA is not set");
        Path path = Paths.get(rata, "work", "cfg", "rmp.json");
        Map<String, Object> root;
        try {
            root = Json.object(Json.parse(new String(Files.readAllBytes(path), StandardCharsets.UTF_8)));
        } catch (IOException e) {
            throw new RmpException("invalid_argument", path + ": " + e.getMessage() + " (run rata install)");
        }
        Map<String, Object> services = Json.object(root.getOrDefault("services", Map.of()));
        if (services.containsKey(name)) return new RmpJson(root, Json.object(services.get(name)));
        List<String> folded = new ArrayList<>();
        for (String k : services.keySet()) if (k.equalsIgnoreCase(name)) folded.add(k);
        if (folded.size() == 1) return new RmpJson(root, Json.object(services.get(folded.get(0))));
        throw new RmpException("invalid_argument", "no RMP service '" + name + "' in " + root.get("root") + " (configured: "
                + (services.isEmpty() ? "none" : String.join(", ", services.keySet())) + ")");
    }

    Path privateDir() {
        return Paths.get((String) root.get("private"));
    }

    Path publicDir() {
        return Paths.get((String) root.get("public"));
    }

    Map<String, Object> section(String name) {
        Object s = service.get(name);
        return s == null || s == Json.NULL ? null : Json.object(s);
    }

    static List<String> readSecrets(Path dir, String file) {
        Path p = dir.resolve(file);
        try {
            return Wire.parseSecrets(file, new String(Files.readAllBytes(p), StandardCharsets.UTF_8));
        } catch (IOException e) {
            throw new RmpException("invalid_argument", p + ": " + e.getMessage());
        }
    }

    static long num(Map<String, Object> m, String key) {
        return ((Number) m.get(key)).longValue();
    }
}
