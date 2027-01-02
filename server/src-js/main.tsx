import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import "./ui/tokens.css";
import "./ui/base.css";
import "./ui/editor.css";
import { BlocksPage } from "./blocks/BlocksPage";
import { FlowsPage } from "./flows/FlowsPage";
import { HelpPage } from "./help/HelpPage";
import { SettingsPage } from "./settings/SettingsPage";
import { StatusPage } from "./status/StatusPage";
import { takeTokenFromAddress } from "./ui/api";
import { DialogHost } from "./ui/dialog";

takeTokenFromAddress();
const PAGES: Record<string, [title: string, Page: () => React.JSX.Element]> = {
  "/flows": ["Flows", FlowsPage],
  "/blocks": ["Blocks", BlocksPage],
  "/help": ["Help", HelpPage],
  "/settings": ["Project settings", SettingsPage],
};
const [title, Page] = PAGES[location.pathname] ?? [null, StatusPage];
if (title) document.title = `${title} · RBP task server`;
createRoot(document.getElementById("root")!).render(<StrictMode><Page /><DialogHost /></StrictMode>);
