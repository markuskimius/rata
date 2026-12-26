// RMP, the rata messaging protocol, for Node: a client and a server.
// The protocol is described in docs/rmp/reference/protocol.md in the rata repository.

export { Client } from './client.js';
export { BUILTIN_TOPICS, Checks, Server, ServerReply } from './server.js';
export { DEFAULT_PORT, IdGen, Reply, RmpError, SUBPROTOCOL, ServiceStatus, splitId } from './messages.js';
export { newSecret, proof } from './wire.js';
export { clientOptionsForService, readSecret, readSecrets, serverOptionsForService } from './config.js';
