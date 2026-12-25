import socket
import sys

PORT = 5037


def main():
    try:
        with socket.create_connection(("127.0.0.1", PORT), timeout=3) as server:
            server.sendall(b"000chost:version")
            answer = server.makefile("rb").read(12)
    except OSError:
        sys.exit(1)
    print(int(answer[8:12], 16))


main()
