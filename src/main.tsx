// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

import { Tooltip } from "@base-ui/react/tooltip";
import { QueryClientProvider } from "@tanstack/react-query";
import { createRoot } from "react-dom/client";
import { App } from "./features/shell/App";
import { client } from "./lib/store";
import "./styles/tokens.css";

const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <QueryClientProvider client={client}>
      <Tooltip.Provider delay={500}>
        <App />
      </Tooltip.Provider>
    </QueryClientProvider>,
  );
}
