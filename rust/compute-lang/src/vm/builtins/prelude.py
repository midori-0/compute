# ComputePy prelude: builtins written in ComputePy itself.
#
# This module runs with the builtins dict as its globals, so everything defined here is a
# builtin. Native builtins handle builtin values directly; when they would need to call
# Python code (a user __eq__, a generator argument, a key= function) they fall back to the
# function here named "_" + their qualified name, with dots replaced by underscores.
# Because these run on the interpreter like any other code, they can be paused at any
# instruction too.

_MISSING = object()


def print(*args, sep=" ", end="\n"):
    if sep is None:
        sep = " "
    if end is None:
        end = "\n"
    _write(sep.join([str(a) for a in args]) + end)


def map(function, *iterables):
    if len(iterables) == 1:
        for x in iterables[0]:
            yield function(x)
    else:
        for args in zip(*iterables):
            yield function(*args)


def filter(function, iterable):
    for x in iterable:
        if (x if function is None else function(x)):
            yield x


_FILE_MODES = ("r", "w", "a", "rb", "wb", "ab")


def open(path, mode="r"):
    import host
    if mode not in _FILE_MODES:
        raise ValueError("invalid mode: " + repr(mode))
    binary = len(mode) == 2
    if mode[0] == "r":
        data = host.call("fs.read", path, binary)
    else:
        data = b"" if binary else ""
        # Creating (or emptying) the file now reports a bad path at open(), as in Python.
        host.call("fs.write", path, data, mode[0] == "a")
    return _File(path, mode, binary, data)


class _File:
    # A file read whole when opened, or written in chunks that go to the host on flush()
    # and close().

    def __init__(self, path, mode, binary, data):
        self.name = path
        self.mode = mode
        self.binary = binary
        self.data = data
        self.pos = 0
        self.pending = []
        self.closed = False

    def _check(self, reading):
        if self.closed:
            raise ValueError("I/O operation on closed file")
        if reading != (self.mode[0] == "r"):
            raise OSError("not readable" if reading else "not writable")

    def read(self, size=-1):
        self._check(True)
        end = len(self.data) if size < 0 else min(len(self.data), self.pos + size)
        chunk = self.data[self.pos:end]
        self.pos = end
        return chunk

    def readline(self):
        self._check(True)
        nl = b"\n" if self.binary else "\n"
        i = self.data.find(nl, self.pos)
        end = len(self.data) if i < 0 else i + 1
        line = self.data[self.pos:end]
        self.pos = end
        return line

    def readlines(self):
        return list(self)

    def __iter__(self):
        return self

    def __next__(self):
        line = self.readline()
        if not line:
            raise StopIteration
        return line

    def write(self, data):
        self._check(False)
        if self.binary:
            if type(data) is not bytes:
                raise TypeError("a bytes-like object is required, not '" + type(data).__name__ + "'")
        elif type(data) is not str:
            raise TypeError("write() argument must be str, not " + type(data).__name__)
        self.pending.append(data)
        return len(data)

    def flush(self):
        if self.pending:
            import host
            if self.binary:
                data = b"".join(self.pending)
            else:
                data = "".join(self.pending)
            self.pending = []
            host.call("fs.write", self.name, data, True)

    def close(self):
        if not self.closed:
            if self.mode[0] != "r":
                self.flush()
            self.closed = True

    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc, tb):
        self.close()
        return False


# ---- fallbacks for builtin functions ----

def _repr_item(x, seen):
    t = type(x)
    if t is list or t is tuple or t is dict or t is set:
        return _repr_impl(x, seen)
    return repr(x)


def _repr_impl(value, seen):
    t = type(value)
    if t is list or t is tuple or t is dict or t is set:
        for s in seen:
            if s is value:
                if t is list:
                    return "[...]"
                if t is dict:
                    return "{...}"
                if t is set:
                    return "set(...)"
                return "(...)"
        seen.append(value)
        try:
            if t is list:
                return "[" + ", ".join([_repr_item(x, seen) for x in value]) + "]"
            if t is tuple:
                if len(value) == 1:
                    return "(" + _repr_item(value[0], seen) + ",)"
                return "(" + ", ".join([_repr_item(x, seen) for x in value]) + ")"
            if t is dict:
                return "{" + ", ".join([_repr_item(k, seen) + ": " + _repr_item(v, seen) for k, v in value.items()]) + "}"
            if not value:
                return "set()"
            return "{" + ", ".join([_repr_item(x, seen) for x in value]) + "}"
        finally:
            seen.pop()
    if isinstance(value, BaseException):
        args = value.args
        if len(args) == 1:
            return type(value).__name__ + "(" + repr(args[0]) + ")"
        return type(value).__name__ + "(" + ", ".join([repr(a) for a in args]) + ")"
    return "<" + type(value).__name__ + " object>"


def _repr(value):
    return _repr_impl(value, [])


def _format_value(value, conversion, spec):
    return format(_format_value_builtin(value, conversion), spec)


def _str_mod(fmt, args):
    # "fmt % args" where some argument has a user __str__/__repr__: convert those
    # arguments to strings here, then let the native formatter do the rest.
    keyed = type(args) is dict
    values = args if keyed or type(args) is tuple else (args,)
    converted = dict(values) if keyed else list(values)
    i = 0
    pos = 0
    n = len(fmt)
    while i < n:
        if fmt[i] != "%":
            i += 1
            continue
        i += 1
        if i < n and fmt[i] == "%":
            i += 1
            continue
        key = None
        if i < n and fmt[i] == "(":
            end = fmt.index(")", i)
            key = fmt[i + 1:end]
            i = end + 1
        while i < n and fmt[i] in "-+ #0123456789.":
            i += 1
        kind = fmt[i] if i < n else "s"
        i += 1
        if key is None:
            if pos >= len(converted):
                raise TypeError("not enough arguments for format string")
            index = pos
            pos += 1
        else:
            index = key
        if kind == "s":
            converted[index] = str(converted[index])
        elif kind == "r":
            converted[index] = repr(converted[index])
        elif kind == "a":
            converted[index] = ascii(converted[index])
    return fmt % (converted if keyed else tuple(converted))


def _contains(container, item):
    for x in container:
        if x is item or x == item:
            return True
    return False


def _eq(a, b):
    if type(a) is dict:
        if len(a) != len(b):
            return False
        for k, v in a.items():
            if k not in b:
                return False
            w = b[k]
            if not (v is w or v == w):
                return False
        return True
    if type(a) is set:
        if len(a) != len(b):
            return False
        for x in a:
            if x not in b:
                return False
        return True
    if len(a) != len(b):
        return False
    for x, y in zip(a, b):
        if not (x is y or x == y):
            return False
    return True


def _ordered(x, y, op):
    if op == "<":
        return x < y
    if op == "<=":
        return x <= y
    if op == ">":
        return x > y
    return x >= y


def _compare(a, b, op):
    if op == "==":
        return _eq(a, b)
    if op == "!=":
        return not _eq(a, b)
    if type(a) is set:
        if op == "<=":
            return a.issubset(b)
        if op == ">=":
            return a.issuperset(b)
        if op == "<":
            return len(a) < len(b) and a.issubset(b)
        return len(a) > len(b) and a.issuperset(b)
    for x, y in zip(a, b):
        if x is y or x == y:
            continue
        return _ordered(x, y, op)
    return _ordered(len(a), len(b), op)


def _list(iterable=()):
    out = []
    for x in iterable:
        out.append(x)
    return out


def _list_tail(out, iterable):
    while _list_drain(out, iterable):
        pass
    return out


def _tuple(iterable=()):
    return tuple(_list(iterable))


def _set(iterable=()):
    return set(_list(iterable))


def _bytes(source=b""):
    return bytes(_list(source))


def _dict(source=(), **kwargs):
    d = {}
    for k, v in source:
        d[k] = v
    for k, v in kwargs.items():
        d[k] = v
    return d


def _extreme(args, key, default, name, greater):
    items = args[0] if len(args) == 1 else args
    best = _MISSING
    best_key = None
    for x in items:
        k = x if key is None else key(x)
        if best is _MISSING or (k > best_key if greater else k < best_key):
            best = x
            best_key = k
    if best is _MISSING:
        if default is _MISSING:
            raise ValueError(name + "() arg is an empty sequence")
        return default
    return best


def _min(*args, key=None, default=_MISSING):
    return _extreme(args, key, default, "min", False)


def _max(*args, key=None, default=_MISSING):
    return _extreme(args, key, default, "max", True)


def _sum(iterable, start=0):
    total = start
    for x in iterable:
        total = total + x
    return total


# The rest of sum/any/all over a generator, after a value the native fold can't handle.
def _sum_tail(it, total, x):
    total = total + x
    for x in it:
        total = total + x
    return total


def _any_tail(it, x):
    if x:
        return True
    return _any(it)


def _all_tail(it, x):
    if not x:
        return False
    return _all(it)


def _any(iterable):
    for x in iterable:
        if x:
            return True
    return False


def _all(iterable):
    for x in iterable:
        if not x:
            return False
    return True


def _sorted(iterable, key=None, reverse=False):
    items = list(iterable)
    keys = items if key is None else [key(x) for x in items]
    return _sort_pairs(keys, items, reverse)


def __sort_pairs(keys, items, reverse):
    # Stable bottom-up merge sort, used when keys need Python comparisons.
    pairs = list(zip(keys, items))
    n = len(pairs)
    width = 1
    while width < n:
        merged = []
        for lo in range(0, n, 2 * width):
            mid = min(lo + width, n)
            hi = min(lo + 2 * width, n)
            i = lo
            j = mid
            while i < mid and j < hi:
                a = pairs[i][0]
                b = pairs[j][0]
                if (a < b) if reverse else (b < a):
                    merged.append(pairs[j])
                    j += 1
                else:
                    merged.append(pairs[i])
                    i += 1
            merged.extend(pairs[i:mid])
            merged.extend(pairs[j:hi])
        pairs = merged
        width *= 2
    return [p[1] for p in pairs]


def _enumerate(iterable, start=0):
    n = start
    for x in iterable:
        yield (n, x)
        n += 1


def _zip(*iterables):
    its = [iter(x) for x in iterables]
    if not its:
        return
    while True:
        row = []
        for it in its:
            try:
                row.append(next(it))
            except StopIteration:
                return
        yield tuple(row)


def _next(iterator, default):
    try:
        return next(iterator)
    except StopIteration:
        return default


def _getattr(obj, name, default):
    try:
        return getattr(obj, name)
    except AttributeError:
        return default


def _hasattr(obj, name):
    try:
        getattr(obj, name)
        return True
    except AttributeError:
        return False


def _divmod(a, b):
    return (a // b, a % b)


# ---- fallbacks for methods ----

def _str_join(sep, iterable):
    return sep.join(_list(iterable))


def _bytes_join(sep, iterable):
    return sep.join(_list(iterable))


def _list_extend(lst, iterable):
    for x in iterable:
        lst.append(x)


def _list_sort(lst, key=None, reverse=False):
    lst[:] = _sorted(lst, key=key, reverse=reverse)


def _assign_slice(lst, index, values):
    lst[index] = _list(values)


def _find(seq, x, start, stop):
    n = len(seq)
    if start < 0:
        start = max(0, start + n)
    if stop < 0:
        stop = max(0, stop + n)
    i = start
    while i < stop and i < n:
        y = seq[i]
        if y is x or y == x:
            return i
        i += 1
    return -1


def _list_index(lst, x, start=0, stop=None):
    i = _find(lst, x, start, len(lst) if stop is None else stop)
    if i < 0:
        raise ValueError("list.index(x): x not in list")
    return i


def _tuple_index(t, x, start=0, stop=None):
    i = _find(t, x, start, len(t) if stop is None else stop)
    if i < 0:
        raise ValueError("tuple.index(x): x not in tuple")
    return i


def _list_count(lst, x):
    n = 0
    for y in lst:
        if y is x or y == x:
            n += 1
    return n


def _tuple_count(t, x):
    return _list_count(t, x)


def _list_remove(lst, x):
    i = _find(lst, x, 0, len(lst))
    if i < 0:
        raise ValueError("list.remove(x): x not in list")
    del lst[i]


def _dict_update(d, source=(), **kwargs):
    if hasattr(source, "keys"):
        for k in source.keys():
            d[k] = source[k]
    else:
        for k, v in source:
            d[k] = v
    for k, v in kwargs.items():
        d[k] = v


def _set_update(s, *others):
    for o in others:
        for x in o:
            s.add(x)


def _set_union(s, *others):
    return s.union(*[_list(o) for o in others])


def _set_intersection(s, *others):
    return s.intersection(*[_list(o) for o in others])


def _set_difference(s, *others):
    return s.difference(*[_list(o) for o in others])


def _set_symmetric_difference(s, other):
    return s.symmetric_difference(_list(other))


def _set_issubset(s, other):
    return s.issubset(_list(other))


def _set_issuperset(s, other):
    return s.issuperset(_list(other))


def _set_isdisjoint(s, other):
    return s.isdisjoint(_list(other))


def _format_field(field, args, kwargs, counter):
    # Returns the formatted text of one "{...}" field.
    conversion = None
    spec = ""
    depth = 0
    split = -1
    for i in range(len(field)):
        c = field[i]
        if c == "[":
            depth += 1
        elif c == "]":
            depth -= 1
        elif depth == 0 and (c == "!" or c == ":"):
            split = i
            break
    head = field if split < 0 else field[:split]
    rest = "" if split < 0 else field[split:]
    if rest.startswith("!"):
        conversion = rest[1:2]
        rest = rest[2:]
    if rest.startswith(":"):
        spec = rest[1:]
    if "{" in spec:
        spec = _str_format_impl(spec, args, kwargs, counter)
    # Field name: first part, then .attr and [key] accessors.
    end = len(head)
    for i in range(len(head)):
        if head[i] == "." or head[i] == "[":
            end = i
            break
    first = head[:end]
    if first == "":
        value = args[counter[0]]
        counter[0] += 1
    elif first.isdigit():
        value = args[int(first)]
    else:
        value = kwargs[first]
    rest = head[end:]
    while rest:
        if rest[0] == ".":
            j = 1
            while j < len(rest) and rest[j] != "." and rest[j] != "[":
                j += 1
            value = getattr(value, rest[1:j])
            rest = rest[j:]
        else:
            j = rest.index("]")
            key = rest[1:j]
            value = value[int(key)] if key.isdigit() else value[key]
            rest = rest[j + 1:]
    if conversion == "r":
        value = repr(value)
    elif conversion == "a":
        value = ascii(value)
    elif conversion == "s":
        value = str(value)
    return format(value, spec)


def _str_format_impl(fmt, args, kwargs, counter):
    out = []
    i = 0
    n = len(fmt)
    while i < n:
        c = fmt[i]
        if c == "{":
            if i + 1 < n and fmt[i + 1] == "{":
                out.append("{")
                i += 2
                continue
            depth = 1
            j = i + 1
            while j < n and depth:
                if fmt[j] == "{":
                    depth += 1
                elif fmt[j] == "}":
                    depth -= 1
                j += 1
            if depth:
                raise ValueError("Single '{' encountered in format string")
            out.append(_format_field(fmt[i + 1:j - 1], args, kwargs, counter))
            i = j
        elif c == "}":
            if i + 1 < n and fmt[i + 1] == "}":
                out.append("}")
                i += 2
                continue
            raise ValueError("Single '}' encountered in format string")
        else:
            out.append(c)
            i += 1
    return "".join(out)


def _str_format(fmt, *args, **kwargs):
    return _str_format_impl(fmt, args, kwargs, [0])
