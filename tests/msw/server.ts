import { setupServer } from "msw/node";
import { handlers } from "./handlers";
import { unhandledInvokeHandler } from "./unhandledInvokes";

export const server = setupServer(...handlers, unhandledInvokeHandler);
