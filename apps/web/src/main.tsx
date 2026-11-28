import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter } from "react-router-dom";
import "@goosefs/ui/tokens.css";
import { App } from "./App";
import "./app.css";

const root = document.getElementById("root");
if (!root) {
  throw new Error("缺少 #root");
}

createRoot(root).render(
  <StrictMode>
    <BrowserRouter>
      <App />
    </BrowserRouter>
  </StrictMode>,
);
