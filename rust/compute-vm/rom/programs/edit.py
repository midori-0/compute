# edit: a text editor for the computer's files.
#
#     edit thing.py
#
# Typing edits the file; the arrow keys, Home, End, Page Up and Page Down move the cursor,
# and the mouse places it and scrolls. Enter keeps the line's indent, and adds one after a
# line ending in ":". While a word is being typed, the rest of the best match from the
# file's words, Python's keywords and builtins, and the computer's modules appears in grey;
# Tab takes it, and with nothing suggested, Tab indents. Save and Exit are the buttons at
# the bottom. A file that doesn't exist yet is created when it is first saved.
import fs
import keys
import screen
from events import events

# Height of a line of text, in pixels: the default on every tier.
LINE = 6
INDENT = "    "
# The most of a line drawn.
MAX_DRAWN = 2000

TEXT = 0xFFFFFF
SUGGESTION = 0x808080
KEYWORD = 0x569CD6
STRING = 0xE5C07B
COMMENT = 0x6A9955
NUMBER = 0xD19A66
CURSOR = 0xFFFFFF
BAR = 0x303030
BUTTON = 0x555555

KEYWORDS = set(
    "False None True and as assert break class continue def del elif else except finally"
    " for from global if import in is lambda nonlocal not or pass raise return try while"
    " with yield".split()
)
BUILTINS = (
    "abs all any bin bool bytes callable chr classmethod delattr dict divmod enumerate"
    " filter float format getattr hasattr hash hex id input int isinstance issubclass iter"
    " len list map max min next object oct open ord pow print property range repr reversed"
    " round set setattr slice sorted staticmethod str sum super tuple type zip argv"
    " Exception ValueError TypeError KeyError IndexError AttributeError RuntimeError"
    " StopIteration OSError FileNotFoundError TimeoutError DeviceError KeyboardInterrupt"
    " MemoryError ZeroDivisionError NotImplementedError"
).split()
MODULES = [
    "computer", "devices", "events", "fs", "keys", "math",
    "recipes", "redstone", "screen", "time", "traceback",
]


def is_word_char(c):
    return c.isalnum() or c == "_"


def scan(line, state):
    """Colours a line: returns its (text, colour) runs, and the triple quote of a string
    still open at its end, or None. state is the triple quote of a string still open from
    the lines before it, or None."""
    runs = []

    def add(text, color):
        if not text:
            return
        if runs and runs[-1][1] == color:
            runs[-1] = (runs[-1][0] + text, color)
        else:
            runs.append((text, color))

    i = 0
    n = len(line)
    if state is not None:
        end = line.find(state)
        if end < 0:
            add(line, STRING)
            return runs, state
        i = end + 3
        add(line[:i], STRING)
    while i < n:
        c = line[i]
        if c == "#":
            add(line[i:], COMMENT)
            break
        if c == "'" or c == '"':
            quote = c * 3 if line[i:i + 3] == c * 3 else c
            j = i + len(quote)
            while j < n:
                if line[j] == "\\":
                    j += 2
                elif line[j:j + len(quote)] == quote:
                    j += len(quote)
                    break
                else:
                    j += 1
            else:
                add(line[i:], STRING)
                # A triple-quoted string goes on to the next lines.
                return runs, quote if len(quote) == 3 else None
            add(line[i:j], STRING)
            i = j
        elif c.isdigit():
            j = i
            while j < n and (is_word_char(line[j]) or line[j] == "."):
                j += 1
            add(line[i:j], NUMBER)
            i = j
        elif is_word_char(c):
            j = i
            while j < n and is_word_char(line[j]):
                j += 1
            word = line[i:j]
            add(word, KEYWORD if word in KEYWORDS else TEXT)
            i = j
        else:
            add(c, TEXT)
            i += 1
    return runs, None


def words_of(line, into):
    """Adds the words of three or more letters in line to the set into."""
    i = 0
    n = len(line)
    while i < n:
        if is_word_char(line[i]):
            j = i
            while j < n and is_word_char(line[j]):
                j += 1
            if j - i >= 3 and not line[i].isdigit():
                into.add(line[i:j])
            i = j
        else:
            i += 1


class Editor:
    def __init__(self, path, text):
        self.path = path
        self.lines = text.replace("\r\n", "\n").replace("\t", INDENT).split("\n")
        if len(self.lines) > 1 and self.lines[-1] == "":
            self.lines.pop()
        self.row = 0
        self.col = 0
        # The column up and down try to keep.
        self.want = 0
        self.top = 0
        self.scroll_x = 0
        self.rows = (screen.height - LINE) // LINE
        self.modified = False
        self.message = None
        self.exit_asked = False
        # The open triple quote at the start of each line, as far as worked out.
        self.states = [None]
        # Cached coloured runs for drawn lines: row -> (start_state, runs).
        self.run_cache = {}
        # Words in the file outside the cursor's line, and the line they leave out.
        self.words = set()
        self.words_row = -1
        # The buttons drawn last, as (label, left, right), and their measured widths.
        self.buttons = []
        self.button_widths = [(label, screen.measure(label) + 4) for label in ("Exit", "Save")]

    # ---- editing ----

    def changed(self, row, lines=False):
        """The line at row changed, so the colours of the lines after it may have too.
        lines says whether lines were added or removed, which changes the file's words
        outside the cursor's line."""
        self.modified = True
        self.exit_asked = False
        del self.states[row + 1:]
        if lines:
            self.words_row = -1
            if self.run_cache:
                self.run_cache = {r: v for r, v in self.run_cache.items() if r < row}
        else:
            self.run_cache.pop(row, None)

    def insert(self, text):
        text = text.replace("\r\n", "\n").replace("\r", "\n").replace("\t", INDENT)
        line = self.lines[self.row]
        before = line[:self.col]
        after = line[self.col:]
        parts = text.split("\n")
        first = self.row
        if len(parts) == 1:
            self.lines[self.row] = before + text + after
            self.col += len(text)
        else:
            self.lines[self.row] = before + parts[0]
            rest = parts[1:]
            last = rest[-1]
            rest[-1] = last + after
            self.lines[self.row + 1:self.row + 1] = rest
            self.row += len(rest)
            self.col = len(last)
        self.want = self.col
        self.changed(first, len(parts) > 1)

    def newline(self):
        line = self.lines[self.row]
        indent = line[:len(line) - len(line.lstrip(" "))]
        indent = indent[:self.col]
        if line[:self.col].rstrip().endswith(":"):
            indent += INDENT
        self.insert("\n" + indent)

    def backspace(self):
        line = self.lines[self.row]
        if self.col > 0:
            # In the indent, go back to the previous indent level.
            start = self.col - 1
            if line[:self.col].strip(" ") == "":
                start = max(0, self.col - (self.col - 1) % len(INDENT) - 1)
            self.lines[self.row] = line[:start] + line[self.col:]
            self.col = start
            self.changed(self.row)
        elif self.row > 0:
            self.col = len(self.lines[self.row - 1])
            self.lines[self.row - 1] += line
            del self.lines[self.row]
            self.row -= 1
            self.changed(self.row, True)
        self.want = self.col

    def delete(self):
        line = self.lines[self.row]
        if self.col < len(line):
            self.lines[self.row] = line[:self.col] + line[self.col + 1:]
            self.changed(self.row)
        elif self.row + 1 < len(self.lines):
            self.lines[self.row] = line + self.lines[self.row + 1]
            del self.lines[self.row + 1]
            self.changed(self.row, True)

    def tab(self):
        rest = self.suggestion()
        if rest:
            self.insert(rest)
        else:
            self.insert(" " * (len(INDENT) - self.col % len(INDENT)))

    # ---- moving ----

    def move_to(self, row, col):
        self.row = max(0, min(row, len(self.lines) - 1))
        self.col = max(0, min(col, len(self.lines[self.row])))

    def key(self, key):
        line = self.lines[self.row]
        if key == keys.ENTER or key == keys.KP_ENTER:
            self.newline()
        elif key == keys.BACKSPACE:
            self.backspace()
        elif key == keys.DELETE:
            self.delete()
        elif key == keys.TAB:
            self.tab()
        elif key == keys.LEFT:
            if self.col > 0:
                self.col -= 1
            elif self.row > 0:
                self.move_to(self.row - 1, len(self.lines[self.row - 1]))
            self.want = self.col
        elif key == keys.RIGHT:
            if self.col < len(line):
                self.col += 1
            elif self.row + 1 < len(self.lines):
                self.move_to(self.row + 1, 0)
            self.want = self.col
        elif key == keys.UP:
            self.move_to(self.row - 1, self.want)
        elif key == keys.DOWN:
            self.move_to(self.row + 1, self.want)
        elif key == keys.PAGE_UP:
            self.move_to(self.row - (self.rows - 1), self.want)
        elif key == keys.PAGE_DOWN:
            self.move_to(self.row + (self.rows - 1), self.want)
        elif key == keys.HOME:
            # The start of the text, then the very start of the line.
            indent = len(line) - len(line.lstrip(" "))
            self.col = indent if self.col != indent else 0
            self.want = self.col
        elif key == keys.END:
            self.col = len(line)
            self.want = self.col
        else:
            return False
        return True

    def column_at(self, line, x):
        """The column whose left edge is nearest x pixels into line."""
        lo = 0
        hi = len(line)
        while lo < hi:
            mid = (lo + hi + 1) // 2
            if screen.measure(line[:mid]) <= x:
                lo = mid
            else:
                hi = mid - 1
        if lo < len(line):
            left = screen.measure(line[:lo])
            right = screen.measure(line[:lo + 1])
            if x - left > right - x:
                lo += 1
        return lo

    def click(self, x, y):
        """A click at (x, y). Returns True if it asks to exit."""
        if y >= self.rows * LINE:
            for label, left, right in self.buttons:
                if left <= x < right:
                    return self.press(label)
            return False
        row = min(self.top + y // LINE, len(self.lines) - 1)
        self.move_to(row, self.column_at(self.lines[row], x + self.scroll_x))
        self.want = self.col
        return False

    def press(self, label):
        if label == "Save":
            self.save()
            return False
        if self.modified and not self.exit_asked:
            self.exit_asked = True
            self.message = "Unsaved! Exit again"
            return False
        return True

    def scroll(self, lines):
        self.top = max(0, min(self.top + lines, len(self.lines) - 1))

    def save(self):
        try:
            with open(self.path, "w") as f:
                f.write("\n".join(self.lines) + "\n")
        except Exception as e:
            self.message = "Can't save. " + str(e)
            return
        self.modified = False
        self.exit_asked = False
        self.message = "Saved"

    # ---- suggestions ----

    def word_before_cursor(self):
        line = self.lines[self.row]
        start = self.col
        while start > 0 and is_word_char(line[start - 1]):
            start -= 1
        return line[start:self.col]

    def in_code(self):
        """Whether the cursor is in code, not in a string or comment."""
        if self.col <= MAX_DRAWN:
            runs = self.runs_for(self.row)
        else:
            runs, _ = scan(self.lines[self.row], self.state_at(self.row))
        at = 0
        for text, color in runs:
            at += len(text)
            if at >= self.col:
                return color != STRING and color != COMMENT
        return True

    def suggestion(self):
        """The rest of the best word to complete the one being typed, or None."""
        line = self.lines[self.row]
        if self.col < len(line) and is_word_char(line[self.col]):
            return None
        prefix = self.word_before_cursor()
        if not prefix or prefix[0].isdigit() or not self.in_code():
            return None
        if self.words_row != self.row:
            self.words = set()
            for r in range(len(self.lines)):
                if r != self.row:
                    words_of(self.lines[r], self.words)
            self.words_row = self.row
        mine = set()
        words_of(line[:self.col - len(prefix)] + " " + line[self.col:], mine)
        best = None
        for group in (KEYWORDS, BUILTINS, MODULES, self.words, mine):
            for word in group:
                if len(word) > len(prefix) and word.startswith(prefix) and (best is None or word < best):
                    best = word
        return None if best is None else best[len(prefix):]

    # ---- drawing ----

    def state_at(self, row):
        while len(self.states) <= row:
            last = len(self.states) - 1
            _, end = scan(self.lines[last], self.states[last])
            self.states.append(end)
        return self.states[row]

    def keep_cursor_in_view(self, follow):
        if follow and self.row < self.top:
            self.top = self.row
        if follow and self.row >= self.top + self.rows:
            self.top = self.row - self.rows + 1
        x = screen.measure(self.lines[self.row][:self.col])
        if x < self.scroll_x:
            self.scroll_x = max(0, x - screen.width // 4)
        if x >= self.scroll_x + screen.width - 2:
            self.scroll_x = x - screen.width * 3 // 4
        return x

    def runs_for(self, row):
        state = self.state_at(row)
        cached = self.run_cache.get(row)
        if cached is not None and cached[0] == state:
            return cached[1]
        runs, _ = scan(self.lines[row][:MAX_DRAWN], state)
        if len(self.run_cache) > self.rows * 4:
            self.run_cache.clear()
        self.run_cache[row] = (state, runs)
        return runs

    def draw(self, follow=True):
        """Draws the screen; with follow, first scrolls so the cursor is in view."""
        cursor_x = self.keep_cursor_in_view(follow)
        rest = self.suggestion()
        screen.clear()
        for i in range(self.rows):
            row = self.top + i
            if row >= len(self.lines):
                break
            # Very long lines are only drawn in part: a piece of text has a size limit.
            runs = self.runs_for(row)
            if row == self.row and rest:
                runs = with_suggestion(runs, self.col, rest)
            x = -self.scroll_x
            for text, color in runs:
                if x >= screen.width:
                    break
                screen.set_text_color(color)
                x += screen.text(x, i * LINE, text)
        if self.top <= self.row < self.top + self.rows:
            screen.rect(cursor_x - self.scroll_x, (self.row - self.top) * LINE, 1, LINE, CURSOR)
        self.draw_bar()

    def draw_bar(self):
        y = self.rows * LINE
        screen.rect(0, y, screen.width, screen.height - y, BAR)
        screen.set_text_color(TEXT)
        right = screen.width
        self.buttons = []
        for label, w in self.button_widths:
            screen.rect(right - w, y, w, LINE, BUTTON)
            screen.text(right - w + 2, y, label)
            self.buttons.append((label, right - w, right))
            right -= w + 2
        status = self.message
        if status is None:
            status = self.path + ("*" if self.modified else "") + "  " + str(self.row + 1) + ":" + str(self.col + 1)
        limit = right - 2
        if status and screen.measure(status) > limit:
            lo = 0
            hi = len(status)
            while lo < hi:
                mid = (lo + hi + 1) // 2
                if screen.measure(status[:mid]) <= limit:
                    lo = mid
                else:
                    hi = mid - 1
            status = status[:lo]
        screen.text(1, y, status)


def with_suggestion(runs, col, rest):
    """runs with rest, in grey, put in at column col."""
    out = []
    at = 0
    placed = False
    for text, color in runs:
        if not placed and at + len(text) >= col:
            cut = col - at
            if cut > 0:
                out.append((text[:cut], color))
            out.append((rest, SUGGESTION))
            if cut < len(text):
                out.append((text[cut:], color))
            placed = True
        else:
            out.append((text, color))
        at += len(text)
    if not placed:
        out.append((rest, SUGGESTION))
    return out


def main():
    if len(argv) != 2:
        print("Give a file to edit, such as 'edit notes.txt'")
        return
    path = argv[1]
    if fs.isdir(path):
        print("Can't edit " + path + ". It's a directory.")
        return
    text = ""
    if fs.exists(path):
        try:
            with open(path) as f:
                text = f.read()
        except ValueError:
            print("Can't edit " + path + ". It isn't a text file.")
            return
    screen.set_text_scale(LINE)
    editor = Editor(path, text)
    editor.draw()
    for e in events():
        if e.name == "char":
            editor.insert(e.char)
        elif e.name == "paste":
            editor.insert(e.text)
        elif e.name == "key":
            if not editor.key(e.key):
                continue
        elif e.name == "mouse_click" and e.button == 0:
            if editor.click(e.x, e.y):
                break
        elif e.name == "mouse_scroll":
            # Scrolling leaves the cursor where it is; the next key brings it back in view.
            editor.scroll(3 * e.direction)
            editor.draw(False)
            continue
        else:
            continue
        if e.name != "mouse_click":
            editor.message = None
        editor.draw()
    screen.clear()
    screen.set_text_color(0xFFFFFF)
    screen.set_cursor(0, 0)


main()
