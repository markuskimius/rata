"""The quick start in docs/develop/languages/python.md: a service with one topic, and a
client asking it, in one program.

    python quickstart.py [PORT]
"""

import sys

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 7771

# [doc: server]
from rata_rmp import Request, Server, ServerOptions

server = Server(ServerOptions(service="HELLO", listen=[f"127.0.0.1:{PORT}"]))


@server.topic("hello")
def hello(req: Request) -> str:
    return f"hello, {req.content}"


server.start()  # serves on its own threads until server.stop()
# [/doc]

# [doc: client]
from rata_rmp import Client, ClientOptions

with Client.connect(ClientOptions("127.0.0.1", PORT)) as client:
    reply = client.request("hello", "world")
    print(reply.status, reply.content)  # ok hello, world
# [/doc]

server.stop()
