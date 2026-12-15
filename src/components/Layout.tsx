import { Outlet, useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { useTranslation } from "react-i18next";

import { useApp } from "../context/AppContext";
import { useDragWindow } from "../hooks/useDragWindow";
import { IS_MACOS } from "../lib/platform";
import { cn } from "../utils";
import { CommandPalette } from "./CommandPalette";
import { RemoteBanner } from "./RemoteBanner";
import { Sidebar } from "./Sidebar";
import { StatusBanner } from "./StatusBanner";

function isTyping(target: EventTarget | null) {
  return (
    target instanceof HTMLElement &&
    (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable)
  );
}

export function Layout() {
  const { t } = useTranslation();
  const { appError, refreshAppData, activeHost, activeHostId } = useApp();
  const onDrag = useDragWindow();
  const navigate = useNavigate();

  // Cmd+, to open Settings
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === ",") {
        if (isTyping(e.target)) return;
        e.preventDefault();
        navigate({ to: "/settings/{-$category}" });
      }

      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "r") {
        if (isTyping(e.target)) return;
        e.preventDefault();
        refreshAppData();
      }
    };

    window.addEventListener("keydown", handleKeyDown);

    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [navigate, refreshAppData]);

  return (
    <div className="relative flex h-full w-full overflow-hidden bg-background text-primary">
      {/* Full-width top drag bar — spans sidebar + content, with bottom divider */}
      {IS_MACOS && (
        <div
          onMouseDown={onDrag}
          className="absolute inset-x-0 top-0 z-50 h-[28px] border-b border-border-subtle bg-bg-secondary"
        />
      )}
      <Sidebar />
      <div className="relative flex min-w-[600px] flex-1 flex-col overflow-hidden">
        {activeHost ? (
          <div className={IS_MACOS ? "mt-[28px]" : undefined}>
            <RemoteBanner />
          </div>
        ) : null}
        <div
          className={cn(
            "flex-1 overflow-y-auto px-5 pb-5 scrollbar-hide",
            activeHost || !IS_MACOS ? "pt-5" : "pt-[calc(28px+20px)]",
          )}
        >
          <div className="mx-auto flex min-h-full max-w-[1200px] flex-col gap-4">
            {appError ? (
              <StatusBanner
                compact
                title={t("common.dataOutOfDate")}
                description={appError}
                actionLabel={t("common.retry")}
                onAction={refreshAppData}
                tone="danger"
              />
            ) : null}
            {/* Remount the page on a host switch so no view keeps the other machine's state. */}
            <Outlet key={activeHostId ?? "local"} />
          </div>
        </div>
      </div>
      <CommandPalette />
    </div>
  );
}
