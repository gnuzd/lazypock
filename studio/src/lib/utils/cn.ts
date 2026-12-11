import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";

/** Joins class names; the last of two conflicting Tailwind utilities wins. */
export const cn = (...inputs: ClassValue[]) => twMerge(clsx(inputs));
