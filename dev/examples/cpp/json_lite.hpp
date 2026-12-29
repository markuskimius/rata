// json_lite.hpp: just enough JSON for the examples, so they need no other
// library. rata.hpp passes content as JSON text; a real program
// would read and write it with a JSON library of its choice (such as
// nlohmann/json, RapidJSON, or simdjson).
//
// The readers expect valid JSON, which is what the library hands a handler
// or a client: it refuses content that isn't.
#ifndef JSON_LITE_HPP
#define JSON_LITE_HPP

#include <cstdio>
#include <cstdlib>
#include <optional>
#include <string>
#include <string_view>

namespace json {

inline std::string_view ws(std::string_view s) {
    size_t i = 0;
    while (i < s.size() && (s[i] == ' ' || s[i] == '\t' || s[i] == '\n' || s[i] == '\r')) i++;
    return s.substr(i);
}

// The length of the value at the start of s.
inline size_t skip(std::string_view s) {
    size_t i = 0;
    if (s.empty()) return 0;
    if (s[0] == '"') {
        for (i = 1; i < s.size() && s[i] != '"'; i++)
            if (s[i] == '\\') i++;
        return i < s.size() ? i + 1 : i;
    }
    if (s[0] == '{' || s[0] == '[') {
        int depth = 0;
        while (i < s.size()) {
            if (s[i] == '"') {
                i += skip(s.substr(i));
                continue;
            }
            if (s[i] == '{' || s[i] == '[') depth++;
            if (s[i] == '}' || s[i] == ']') depth--;
            i++;
            if (depth == 0) break;
        }
        return i;
    }
    while (i < s.size() && std::string_view(",}] \t\r\n").find(s[i]) == std::string_view::npos) i++;
    return i;
}

inline void utf8(std::string& out, unsigned long c) {
    if (c < 0x80) {
        out += static_cast<char>(c);
    } else if (c < 0x800) {
        out += static_cast<char>(0xC0 | (c >> 6));
        out += static_cast<char>(0x80 | (c & 0x3F));
    } else if (c < 0x10000) {
        out += static_cast<char>(0xE0 | (c >> 12));
        out += static_cast<char>(0x80 | ((c >> 6) & 0x3F));
        out += static_cast<char>(0x80 | (c & 0x3F));
    } else {
        out += static_cast<char>(0xF0 | (c >> 18));
        out += static_cast<char>(0x80 | ((c >> 12) & 0x3F));
        out += static_cast<char>(0x80 | ((c >> 6) & 0x3F));
        out += static_cast<char>(0x80 | (c & 0x3F));
    }
}

// The string the JSON is, unescaped; nothing if it isn't a string.
inline std::optional<std::string> string(std::optional<std::string_view> json) {
    if (!json) return std::nullopt;
    std::string_view s = ws(*json);
    if (s.empty() || s[0] != '"') return std::nullopt;
    std::string out;
    for (size_t i = 1; i < s.size(); i++) {
        char c = s[i];
        if (c == '"') return out;
        if (c != '\\' || i + 1 >= s.size()) {
            out += c;
            continue;
        }
        switch (c = s[++i]) {
        case 'b': out += '\b'; break;
        case 'f': out += '\f'; break;
        case 'n': out += '\n'; break;
        case 'r': out += '\r'; break;
        case 't': out += '\t'; break;
        case 'u': {
            unsigned long u = std::strtoul(std::string(s.substr(i + 1, 4)).c_str(), nullptr, 16);
            i += 4;
            if (u >= 0xD800 && u < 0xDC00 && s.substr(i + 1, 2) == "\\u") {
                u = 0x10000 + ((u - 0xD800) << 10) +
                    (std::strtoul(std::string(s.substr(i + 3, 4)).c_str(), nullptr, 16) - 0xDC00);
                i += 6;
            }
            utf8(out, u);
            break;
        }
        default: out += c; break;  // \" \\ \/
        }
    }
    return std::nullopt;
}

// The number the JSON is; nothing if it isn't a number.
inline std::optional<double> number(std::optional<std::string_view> json) {
    if (!json) return std::nullopt;
    std::string_view s = ws(*json);
    if (s.empty() || !(s[0] == '-' || (s[0] >= '0' && s[0] <= '9'))) return std::nullopt;
    return std::strtod(std::string(s.substr(0, skip(s))).c_str(), nullptr);
}

// The value of `key` in the object the JSON is; nothing if it isn't an
// object or has no such key.
inline std::optional<std::string_view> field(std::optional<std::string_view> json, std::string_view key) {
    if (!json) return std::nullopt;
    std::string_view s = ws(*json);
    if (s.empty() || s[0] != '{') return std::nullopt;
    for (s = ws(s.substr(1)); !s.empty() && s[0] == '"'; s = ws(s.substr(1))) {
        bool found = string(s) == key;
        s = ws(s.substr(skip(s)));  // the key, then ':'
        if (s.empty() || s[0] != ':') return std::nullopt;
        std::string_view value = ws(s.substr(1));
        if (found) return value.substr(0, skip(value));
        s = ws(value.substr(skip(value)));
        if (s.empty() || s[0] != ',') return std::nullopt;
    }
    return std::nullopt;
}

// Element number n (from 0) of the array the JSON is; nothing if it isn't
// an array or has no such element.
inline std::optional<std::string_view> item(std::optional<std::string_view> json, size_t n) {
    if (!json) return std::nullopt;
    std::string_view s = ws(*json);
    if (s.empty() || s[0] != '[') return std::nullopt;
    s = ws(s.substr(1));
    if (s.empty() || s[0] == ']') return std::nullopt;
    for (size_t k = 0; k < n; k++) {
        s = ws(s.substr(skip(s)));
        if (s.empty() || s[0] != ',') return std::nullopt;
        s = ws(s.substr(1));
    }
    return s.substr(0, skip(s));
}

// s as a JSON string, with its quotes.
inline std::string quote(std::string_view s) {
    std::string out = "\"";
    for (char c : s) {
        if (c == '"' || c == '\\') {
            out += '\\';
            out += c;
        } else if (static_cast<unsigned char>(c) < 0x20) {
            char esc[8];
            std::snprintf(esc, sizeof esc, "\\u%04x", static_cast<unsigned char>(c));
            out += esc;
        } else {
            out += c;
        }
    }
    return out + "\"";
}

// A number as JSON, as short as it can be while still exact enough.
inline std::string number_text(double d) {
    char buf[32];
    std::snprintf(buf, sizeof buf, "%.15g", d);
    return buf;
}

}  // namespace json

#endif
