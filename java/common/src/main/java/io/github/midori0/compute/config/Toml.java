package io.github.midori0.compute.config;

import java.util.LinkedHashMap;
import java.util.Map;

/**
 * Reads the small part of TOML that Compute's config files use: comments, {@code [table]}
 * headers, and {@code key = value} lines whose values are integers, floats, booleans or
 * basic strings. Keys come back flattened with dots, such as {@code disc.base_capacity}.
 *
 * <p>Anything else (arrays, inline tables, dates, multi-line strings) is an error, so a
 * file never means something other than what it was read as.
 */
public final class Toml {
    /** A line that isn't valid in this subset. */
    public static final class ParseException extends Exception {
        public final int line;

        ParseException(int line, String message) {
            super("line " + line + ": " + message);
            this.line = line;
        }
    }

    private Toml() {
    }

    /** Values by dotted key: {@link Long}, {@link Double}, {@link Boolean} or {@link String}. */
    public static Map<String, Object> parse(String text) throws ParseException {
        Map<String, Object> values = new LinkedHashMap<>();
        String table = "";
        String[] lines = text.split("\r?\n", -1);
        for (int i = 0; i < lines.length; i++) {
            int n = i + 1;
            String line = stripComment(lines[i], n).strip();
            if (line.isEmpty()) continue;
            if (line.startsWith("[")) {
                if (!line.endsWith("]") || line.startsWith("[[")) throw new ParseException(n, "bad table header");
                table = key(line.substring(1, line.length() - 1).strip(), n);
                continue;
            }
            int eq = line.indexOf('=');
            if (eq < 0) throw new ParseException(n, "expected key = value");
            String key = key(line.substring(0, eq).strip(), n);
            String full = table.isEmpty() ? key : table + "." + key;
            if (values.containsKey(full)) throw new ParseException(n, "'" + full + "' is set twice");
            values.put(full, value(line.substring(eq + 1).strip(), n));
        }
        return values;
    }

    /** A bare or dotted bare key. */
    private static String key(String s, int n) throws ParseException {
        if (s.isEmpty()) throw new ParseException(n, "missing key");
        for (String part : s.split("\\.", -1)) {
            String p = part.strip();
            if (p.isEmpty() || !p.chars().allMatch(c -> c == '_' || c == '-' || Character.isLetterOrDigit(c) && c < 128)) {
                throw new ParseException(n, "bad key '" + s + "'");
            }
        }
        return s.replaceAll("\\s*\\.\\s*", ".");
    }

    private static String stripComment(String line, int n) throws ParseException {
        boolean inString = false;
        for (int i = 0; i < line.length(); i++) {
            char c = line.charAt(i);
            if (inString && c == '\\') {
                i++;
            } else if (c == '"') {
                inString = !inString;
            } else if (c == '#' && !inString) {
                return line.substring(0, i);
            }
        }
        if (inString) throw new ParseException(n, "unterminated string");
        return line;
    }

    private static Object value(String s, int n) throws ParseException {
        if (s.isEmpty()) throw new ParseException(n, "missing value");
        if (s.equals("true")) return Boolean.TRUE;
        if (s.equals("false")) return Boolean.FALSE;
        if (s.startsWith("\"")) return string(s, n);
        String digits = s.replace("_", "");
        if (s.startsWith("_") || s.endsWith("_") || s.contains("__")) throw new ParseException(n, "bad number '" + s + "'");
        try {
            if (digits.matches("[+-]?\\d+")) return Long.parseLong(digits);
            if (digits.matches("[+-]?\\d+(\\.\\d+)?([eE][+-]?\\d+)?")) return Double.parseDouble(digits);
        } catch (NumberFormatException e) {
            throw new ParseException(n, "number out of range '" + s + "'");
        }
        throw new ParseException(n, "unsupported value '" + s + "'");
    }

    private static String string(String s, int n) throws ParseException {
        StringBuilder out = new StringBuilder();
        int i = 1;
        while (i < s.length()) {
            char c = s.charAt(i++);
            if (c == '"') {
                if (i != s.length()) throw new ParseException(n, "text after a string");
                return out.toString();
            }
            if (c == '\\') {
                if (i >= s.length()) break;
                char e = s.charAt(i++);
                switch (e) {
                    case 'n' -> out.append('\n');
                    case 't' -> out.append('\t');
                    case '"' -> out.append('"');
                    case '\\' -> out.append('\\');
                    default -> throw new ParseException(n, "unsupported escape \\" + e);
                }
            } else if (c < ' ') {
                throw new ParseException(n, "control character in a string");
            } else {
                out.append(c);
            }
        }
        throw new ParseException(n, "unterminated string");
    }
}
