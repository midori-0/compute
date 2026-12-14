# The screen: a pixel layer with text drawn over it by Minecraft's font.
import host

width, height = host.call("screen.size")


def clear(color=0x000000):
    host.call("screen.clear", color)


def clear_text():
    """Removes all text, leaving the pixels, and moves the console cursor to the top-left."""
    host.call("screen.clear_text")


def pixel(x, y, color):
    host.call("screen.pixel", x, y, color)


def get_pixel(x, y):
    return host.call("screen.get_pixel", x, y)


def rect(x, y, w, h, color):
    host.call("screen.rect", x, y, w, h, color)


def blit(x, y, w, h, data):
    host.call("screen.blit", x, y, w, h, data)


def text(x, y, text):
    return host.call("screen.text", x, y, text)


def measure(text):
    return host.call("screen.measure", text)


def set_text_color(color):
    host.call("screen.set_text_color", color)


def set_text_scale(height):
    host.call("screen.set_text_scale", height)


def set_cursor(x, y):
    """Moves the console cursor. print() and input() continue at (x, y)."""
    host.call("screen.set_cursor", x, y)


def get_cursor():
    """The console cursor's position as (x, y)."""
    x, y = host.call("screen.get_cursor")
    return (x, y)


def scroll(dy):
    host.call("screen.scroll", dy)
