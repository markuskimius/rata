// rata-dev for Node: rata's library, on the same code as rata itself (the
// rata crate, through a native addon).
//
// - Install: a rata install, its services, their status, starting and
//   stopping them, the monitor's and the scheduler's documents and jobs,
//   and the node in a cluster.
// - rex: REX, the rata expression language.
// - datetime: the rata datetime format.
// - RMP, the rata messaging protocol: Client, Server, and their helpers.
//
// Every failure is a RataError, with a code (RMP's are RmpError, a
// subclass). Browsers import 'rata-dev/browser' (an RMP client only).

import * as datetime from './datetime.js';
import { native } from './native.js';
import * as rex from './rex.js';

export { Install, LEVELS, PATH_NAMES, Report, ReportEntry } from './install.js';
export { DEFAULT_PORT, RataError, Reply, RmpError, SUBPROTOCOL, ServiceStatus, splitId } from './messages.js';
export {
  BUILTIN_TOPICS, Checks, Client, IdGen, Server, ServerReply, clientOptionsForService, defaultServerName, newSecret,
  proof, readSecret, readSecrets, serverOptionsForService,
} from './rmp.js';
export { datetime, rex };

/** This library's version, such as "1.2.3". */
export const version = native.version();
