# Clocks and sleeping.
import host


def time():
    """Seconds since 1970-01-01 UTC."""
    return host.call("time.time")


def monotonic():
    """Seconds since the computer started. It never goes backwards."""
    return host.call("time.monotonic")


def time_ns():
    """Nanoseconds since 1970-01-01 UTC, as an int."""
    return host.call("time.time_ns")


def monotonic_ns():
    """Nanoseconds since the computer started, as an int. It never goes backwards."""
    return host.call("time.monotonic_ns")


def sleep(seconds):
    host.call("time.sleep", seconds)
