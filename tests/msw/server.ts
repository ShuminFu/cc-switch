import { setupServer } from "msw/node";
import { handlers } from "./handlers";
import { fallbackHandlers } from "./generatedHandlers";

// Hand-written handlers first; generated fallbacks cover every other command.
export const server = setupServer(...handlers, ...fallbackHandlers);
