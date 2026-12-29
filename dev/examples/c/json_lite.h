/*
 * json_lite.h: just enough JSON for the examples, so they need no other
 * library. librata passes content as JSON text; a real program
 * would read and write it with a JSON library of its choice (such as
 * cJSON, jansson, or yyjson).
 *
 * The readers expect valid JSON, which is what the library hands a
 * handler or a client: it refuses content that isn't.
 */
#ifndef JSON_LITE_H
#define JSON_LITE_H

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static inline const char *json_ws(const char *p) {
    while (p && (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r')) p++;
    return p;
}

/* The character after the value at p. */
static inline const char *json_skip(const char *p) {
    p = json_ws(p);
    if (*p == '"') {
        for (p++; *p && *p != '"'; p++)
            if (*p == '\\' && p[1]) p++;
        return *p ? p + 1 : p;
    }
    if (*p == '{' || *p == '[') {
        int depth = 0;
        while (*p) {
            if (*p == '"') {
                p = json_skip(p);
                continue;
            }
            if (*p == '{' || *p == '[') depth++;
            if (*p == '}' || *p == ']') depth--;
            p++;
            if (depth == 0) break;
        }
        return p;
    }
    while (*p && *p != ',' && *p != '}' && *p != ']' && *p != ' ' && *p != '\t' && *p != '\n' && *p != '\r') p++;
    return p;
}

static inline void json_utf8(char **out, unsigned long c) {
    char *o = *out;
    if (c < 0x80) {
        *o++ = (char)c;
    } else if (c < 0x800) {
        *o++ = (char)(0xC0 | (c >> 6));
        *o++ = (char)(0x80 | (c & 0x3F));
    } else if (c < 0x10000) {
        *o++ = (char)(0xE0 | (c >> 12));
        *o++ = (char)(0x80 | ((c >> 6) & 0x3F));
        *o++ = (char)(0x80 | (c & 0x3F));
    } else {
        *o++ = (char)(0xF0 | (c >> 18));
        *o++ = (char)(0x80 | ((c >> 12) & 0x3F));
        *o++ = (char)(0x80 | ((c >> 6) & 0x3F));
        *o++ = (char)(0x80 | (c & 0x3F));
    }
    *out = o;
}

/* The string at p, unescaped, into out (len bytes). 0, or -1 if p is NULL
 * or not a string, or the string doesn't fit. */
static inline int json_string(const char *p, char *out, size_t len) {
    p = json_ws(p);
    if (!p || *p != '"' || len == 0) return -1;
    char *o = out, *end = out + len - 1; /* room for the NUL */
    for (p++; *p != '"'; p++) {
        if (!*p || end - o < 4) return -1;
        if (*p != '\\') {
            *o++ = *p;
            continue;
        }
        switch (*++p) {
        case 'b': *o++ = '\b'; break;
        case 'f': *o++ = '\f'; break;
        case 'n': *o++ = '\n'; break;
        case 'r': *o++ = '\r'; break;
        case 't': *o++ = '\t'; break;
        case 'u': {
            char hex[5] = {0};
            memcpy(hex, p + 1, 4);
            unsigned long c = strtoul(hex, NULL, 16);
            p += 4;
            if (c >= 0xD800 && c < 0xDC00 && p[1] == '\\' && p[2] == 'u') {
                memcpy(hex, p + 3, 4);
                c = 0x10000 + ((c - 0xD800) << 10) + (strtoul(hex, NULL, 16) - 0xDC00);
                p += 6;
            }
            json_utf8(&o, c);
            break;
        }
        default: *o++ = *p; break; /* \" \\ \/ */
        }
    }
    *o = '\0';
    return 0;
}

/* The number at p into *out. 0, or -1 if p is NULL or not a number. */
static inline int json_number(const char *p, double *out) {
    p = json_ws(p);
    if (!p || !(*p == '-' || (*p >= '0' && *p <= '9'))) return -1;
    *out = strtod(p, NULL);
    return 0;
}

/* The value of `key` in the object at p, or NULL if p isn't an object or
 * has no such key. */
static inline const char *json_field(const char *p, const char *key) {
    p = json_ws(p);
    if (!p || *p != '{') return NULL;
    for (p = json_ws(p + 1); *p == '"'; p = json_ws(p + 1)) {
        char name[64];
        int found = json_string(p, name, sizeof name) == 0 && strcmp(name, key) == 0;
        p = json_ws(json_skip(p)); /* the key, then ':' */
        if (*p != ':') return NULL;
        const char *value = json_ws(p + 1);
        if (found) return value;
        p = json_ws(json_skip(value));
        if (*p != ',') return NULL;
    }
    return NULL;
}

/* Element number n (from 0) of the array at p, or NULL if p isn't an
 * array or has no such element. */
static inline const char *json_item(const char *p, size_t n) {
    p = json_ws(p);
    if (!p || *p != '[') return NULL;
    p = json_ws(p + 1);
    if (*p == ']') return NULL;
    for (size_t k = 0; k < n; k++) {
        p = json_ws(json_skip(p));
        if (*p != ',') return NULL;
        p = json_ws(p + 1);
    }
    return p;
}

/* s as a JSON string, with its quotes, into out (len bytes). 0, or -1 if
 * it doesn't fit. */
static inline int json_quote(const char *s, char *out, size_t len) {
    size_t n = 0;
    if (len < 3) return -1;
    out[n++] = '"';
    for (; *s; s++) {
        unsigned char c = (unsigned char)*s;
        char esc[8];
        if (c == '"' || c == '\\') {
            esc[0] = '\\', esc[1] = (char)c, esc[2] = '\0';
        } else if (c < 0x20) {
            snprintf(esc, sizeof esc, "\\u%04x", c);
        } else {
            esc[0] = (char)c, esc[1] = '\0';
        }
        size_t k = strlen(esc);
        if (n + k + 2 > len) return -1;
        memcpy(out + n, esc, k);
        n += k;
    }
    out[n++] = '"';
    out[n] = '\0';
    return 0;
}

#endif
