import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { RgbConsole } from "../app/rgb-console";
import "../app/globals.css";

const root = document.getElementById("root");

if (!root) {
  throw new Error("SpatialLume root element is missing");
}

createRoot(root).render(
  <StrictMode>
    <RgbConsole />
  </StrictMode>,
);
