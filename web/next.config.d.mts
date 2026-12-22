// Types for next.config.mjs, so a test can import the real config and check what it says.
import type { NextConfig } from "next";

declare const nextConfig: NextConfig;
export default nextConfig;
