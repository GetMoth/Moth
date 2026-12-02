import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, beforeAll } from "vitest";
import { preloadAll } from "./shell/lazyLoad";

beforeAll(preloadAll);
afterEach(cleanup);
