import { componentSections } from "./components";
import { fxSections } from "./fx";
import { shellSections } from "./shell";
import type { GallerySection } from "./types";

export type { GallerySection };

export const sections: GallerySection[] = [...componentSections, ...fxSections, ...shellSections];
