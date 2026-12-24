import type { ReactNode } from "react";

import { GameSidebar, type AppPage } from "@/components/game-sidebar";
import { SidebarInset, SidebarProvider } from "@/components/ui/sidebar";
import type { GameProfile } from "@/lib/tauri";

type AppShellProps = {
  page: AppPage;
  profiles: GameProfile[];
  selectedProfileId: string | null;
  onPageChange: (page: AppPage) => void;
  onProfileChange: (profileId: string) => void;
  /** Null until Stretched X has loaded what adding a game needs. */
  onAddGame: (() => void) | null;
  onRestore: () => Promise<void>;
  canRestore: boolean;
  children: ReactNode;
};

export function AppShell({
  page,
  profiles,
  selectedProfileId,
  onPageChange,
  onProfileChange,
  onAddGame,
  onRestore,
  canRestore,
  children,
}: AppShellProps) {
  return (
    <SidebarProvider className="app-shell">
      <GameSidebar
        page={page}
        profiles={profiles}
        selectedProfileId={selectedProfileId}
        onPageChange={onPageChange}
        onProfileChange={onProfileChange}
        onAddGame={onAddGame}
        onRestore={onRestore}
        canRestore={canRestore}
      />
      <SidebarInset className="app-main">{children}</SidebarInset>
    </SidebarProvider>
  );
}
