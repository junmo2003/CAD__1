"""Small binary-safe file I/O worker shipped as cadcraft-fileio.exe."""
import os
import sys


def fail(exc: BaseException) -> int:
    sys.stderr.write(f"{type(exc).__name__}: {exc}\n")
    return 1


def main() -> int:
    if len(sys.argv) < 3:
        sys.stderr.write("usage: cadcraft-fileio read|write|delete PATH [MAX_BYTES]\n")
        return 2
    operation, path = sys.argv[1], sys.argv[2]
    try:
        if operation == "read":
            if len(sys.argv) != 4:
                return 2
            limit = int(sys.argv[3])
            with open(path, "rb") as source:
                data = source.read(limit + 1)
            if len(data) > limit:
                sys.stderr.write("file exceeds the drawing size limit\n")
                return 3
            sys.stdout.buffer.write(data)
            sys.stdout.buffer.flush()
            return 0
        if operation == "write":
            with open(path, "wb") as destination:
                while True:
                    chunk = sys.stdin.buffer.read(1024 * 1024)
                    if not chunk:
                        break
                    destination.write(chunk)
                destination.flush()
            return 0
        if operation == "delete":
            os.remove(path)
            return 0
        sys.stderr.write(f"unknown operation: {operation}\n")
        return 2
    except Exception as exc:  # report OS errors back to the Rust host
        return fail(exc)


if __name__ == "__main__":
    raise SystemExit(main())
