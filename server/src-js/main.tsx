import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import "./ui/tokens.css";
import "./ui/base.css";
import { FlowsPage } from "./flows/FlowsPage";
import { StatusPage } from "./status/StatusPage";
import { takeTokenFromAddress } from "./ui/api";

takeTokenFromAddress();
const flows = location.pathname === "/flows";
if (flows) document.title = "Flows · RBP task server";
createRoot(document.getElementById("root")!).render(
  <StrictMode>{flows ? <FlowsPage /> : <StatusPage />}</StrictMode>,
);
