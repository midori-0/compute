# Files and directories on the computer's disk. Use open() to read and write files.
import host


def listdir(path="."):
    return host.call("fs.listdir", path)


def exists(path):
    return host.call("fs.exists", path)


def isdir(path):
    return host.call("fs.isdir", path)


def makedirs(path):
    host.call("fs.makedirs", path)


def remove(path):
    host.call("fs.remove", path)


def rename(src, dst):
    host.call("fs.rename", src, dst)


def copy(src, dst):
    host.call("fs.copy", src, dst)


def getcwd():
    return host.call("fs.getcwd")


def chdir(path):
    host.call("fs.chdir", path)


def getsize(path):
    return host.call("fs.getsize", path)


def free():
    return host.call("fs.free")
