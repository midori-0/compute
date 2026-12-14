package io.github.midori0.compute.client.editor;

import io.github.midori0.compute.bridge.LangKinds;

/**
 * The editor's colour themes. All are dark; Deepslate is the default.
 * Colours are 0xAARRGGBB.
 */
public enum EditorTheme {
    DEEPSLATE("Deepslate",
        0x141517, 0x18191C, 0x1E1F23, 0x26282D, 0x2C2E33, 0x24262B, 0x2A3140, 0x2E4566,
        0x202227, 0x2E3A52, 0x383B42, 0xCDD1D8, 0x7D838D, 0x4B5058, 0x2D3036, 0x454A52,
        0x4FD18B, 0xE8ECF2, 0xFF5A4C, 0xC9A65B, 0x56D4DD, 0x9AA1AB, 0x4FD18B,
        new int[]{0xCDD1D8, 0x7AA2F7, 0x62D196, 0xF0C05A, 0x6B717B, 0x56D4DD, 0xF2D479, 0xB595F5,
            0xE8956B, 0x8FB8F0, 0xF0A35A, 0x9AA1AB, 0xF0C05A, 0xFF5A4C}),
    MIDNIGHT("Midnight",
        0x0A0F16, 0x0D131B, 0x111822, 0x18212E, 0x1D2836, 0x16202C, 0x1C2B40, 0x22406A,
        0x131C28, 0x1F3350, 0x2A3A4E, 0xD4DEEA, 0x6E7F95, 0x3F4D60, 0x1C2734, 0x34465C,
        0x5FA8FF, 0xFFFFFF, 0xFF5370, 0xD9B35F, 0x7EB6FF, 0x8EA0B6, 0x5FD39A,
        new int[]{0xD4DEEA, 0xC792FF, 0xA8E07A, 0xFFB066, 0x5A6B80, 0x7EB6FF, 0xFFD580, 0x5FD9EA,
            0xFF8F8F, 0x7FD6C2, 0xFFB066, 0x8EA0B6, 0xFFB066, 0xFF5370}),
    EMBER("Ember",
        0x15110F, 0x191412, 0x1F1916, 0x29211D, 0x30271F, 0x2A221D, 0x3A2C22, 0x4D3526,
        0x231C18, 0x3D2E24, 0x44372D, 0xE8DBCB, 0x8C7C6D, 0x56493F, 0x30271F, 0x4C3F34,
        0xFF9A4D, 0xFFE9D2, 0xFF5A47, 0xD9A75B, 0xE9B872, 0xA89585, 0xB8D46E,
        new int[]{0xE8DBCB, 0xFF8A5C, 0xB8D46E, 0xF5C46B, 0x7A6B5E, 0xE9B872, 0xF2D58C, 0x8FD3C3,
            0xE6889B, 0xA7C4E0, 0xF5C46B, 0xA89585, 0xF5C46B, 0xFF5A47});

    public final String label;
    public final int chrome, panel, editor, line, divider, hover, rowSelected, selection;
    public final int popup, popupSelected, border, text, dim, faint, guide, guideActive;
    public final int accent, caret, error, folder, pyFile, otherFile, ok;
    /** Colours of the language service's token kinds, by {@link LangKinds} value. */
    private final int[] tokens;

    EditorTheme(String label, int chrome, int panel, int editor, int line, int divider, int hover, int rowSelected,
                int selection, int popup, int popupSelected, int border, int text, int dim, int faint, int guide,
                int guideActive, int accent, int caret, int error, int folder, int pyFile, int otherFile, int ok,
                int[] tokens) {
        this.label = label;
        this.chrome = opaque(chrome);
        this.panel = opaque(panel);
        this.editor = opaque(editor);
        this.line = opaque(line);
        this.divider = opaque(divider);
        this.hover = opaque(hover);
        this.rowSelected = opaque(rowSelected);
        this.selection = opaque(selection);
        this.popup = opaque(popup);
        this.popupSelected = opaque(popupSelected);
        this.border = opaque(border);
        this.text = opaque(text);
        this.dim = opaque(dim);
        this.faint = opaque(faint);
        this.guide = opaque(guide);
        this.guideActive = opaque(guideActive);
        this.accent = opaque(accent);
        this.caret = opaque(caret);
        this.error = opaque(error);
        this.folder = opaque(folder);
        this.pyFile = opaque(pyFile);
        this.otherFile = opaque(otherFile);
        this.ok = opaque(ok);
        this.tokens = new int[tokens.length];
        for (int i = 0; i < tokens.length; i++) this.tokens[i] = opaque(tokens[i]);
    }

    private static int opaque(int rgb) {
        return 0xFF000000 | rgb;
    }

    /** The colour of a token kind; unknown kinds draw as plain text. */
    public int token(int kind) {
        return kind >= 0 && kind < tokens.length ? tokens[kind] : text;
    }

    public EditorTheme next() {
        return values()[(ordinal() + 1) % values().length];
    }

    public static EditorTheme byName(String name) {
        for (EditorTheme t : values()) if (t.name().equalsIgnoreCase(name)) return t;
        return DEEPSLATE;
    }
}
