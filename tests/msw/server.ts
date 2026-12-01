import { setupServer } from "msw/node";
import { handlers } from "./handlers";
import { unmockedIpcHandler } from "./unmockedIpc";

export const server = setupServer(...handlers, unmockedIpcHandler);
