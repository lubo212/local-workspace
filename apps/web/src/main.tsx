import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter } from "react-router-dom";
import "@shadeui/ui/styles.css";
import "@goosefs/ui/tokens.css";
import { App } from "./App";
import { AuthProvider } from "./hooks/useAuth";
import "./app.css";

const root = document.getElementById("root");
if (!root) {
  throw new Error("缺少 #root");
}

createRoot(root).render(
  <StrictMode>
    <BrowserRouter>
      <AuthProvider>
        <App />
      </AuthProvider>
    </BrowserRouter>
  </StrictMode>,
);
