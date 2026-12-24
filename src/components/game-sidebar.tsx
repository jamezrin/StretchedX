import { Monitor, Plus, Settings, ShieldCheck } from "lucide-react";

import { Separator } from "@/components/ui/separator";
import { Button } from "@/components/ui/button";
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupContent,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
} from "@/components/ui/sidebar";
import type { GameProfile } from "@/lib/tauri";

export type AppPage = "games" | "displays" | "settings";

type GameSidebarProps = {
  page: AppPage;
  profiles: GameProfile[];
  selectedProfileId: string | null;
  onPageChange: (page: AppPage) => void;
  onProfileChange: (profileId: string) => void;
  /** Null until Stretched X has loaded what adding a game needs. */
  onAddGame: (() => void) | null;
  onRestore: () => Promise<void>;
  canRestore: boolean;
};

const navigation = [
  { page: "displays" as const, label: "Displays", icon: Monitor },
  { page: "settings" as const, label: "Settings", icon: Settings },
];

const artworkTone = ["rust", "counter", "apex"] as const;

export function GameSidebar({
  page,
  profiles,
  selectedProfileId,
  onPageChange,
  onProfileChange,
  onAddGame,
  onRestore,
  canRestore,
}: GameSidebarProps) {
  return (
    <Sidebar collapsible="none" className="app-sidebar">
      <SidebarHeader>
        <Button
          className="brand"
          type="button"
          variant="ghost"
          onClick={() => onPageChange("games")}
          aria-label="Stretched X home"
        >
          Stretched <span>X</span>
        </Button>
        <Button
          className="add-game-button" disabled={onAddGame === null}
          onClick={() => onAddGame?.()}
        >
          <Plus data-icon="inline-start" /> Add game
        </Button>
      </SidebarHeader>
      <SidebarContent>
        <SidebarGroup className="games-group">
          <SidebarGroupLabel>YOUR GAMES</SidebarGroupLabel>
          <SidebarGroupContent>
            {profiles.length === 0 ? <p className="games-empty">None yet</p> : null}
            <SidebarMenu aria-label="Game profiles">
              {profiles.map((profile, index) => (
                <SidebarMenuItem key={profile.id}>
                  <SidebarMenuButton
                    type="button"
                    isActive={page === "games" && selectedProfileId === profile.id}
                    aria-current={page === "games" && selectedProfileId === profile.id ? "page" : undefined}
                    onClick={() => onProfileChange(profile.id)}
                  >
                    <span
                      className="game-artwork"
                      data-tone={artworkTone[index % artworkTone.length]}
                      aria-hidden="true"
                    >
                      {profile.game.name.slice(0, 1)}
                    </span>
                    <span>{profile.game.name}</span>
                  </SidebarMenuButton>
                </SidebarMenuItem>
              ))}
            </SidebarMenu>
          </SidebarGroupContent>
        </SidebarGroup>
        <Separator />
        <SidebarGroup>
          <SidebarGroupContent>
            <SidebarMenu className="primary-navigation" aria-label="Primary navigation">
              {navigation.map(({ page: destination, label, icon: Icon }) => (
                <SidebarMenuItem key={destination}>
                  <SidebarMenuButton
                    type="button"
                    isActive={page === destination}
                    aria-current={page === destination ? "page" : undefined}
                    onClick={() => onPageChange(destination)}
                  >
                    <Icon aria-hidden="true" />
                    <span>{label}</span>
                  </SidebarMenuButton>
                </SidebarMenuItem>
              ))}
            </SidebarMenu>
          </SidebarGroupContent>
        </SidebarGroup>
      </SidebarContent>
      <SidebarFooter>
        <Separator />
        <Button
          className="recovery-control" type="button" variant="ghost"
          disabled={!canRestore} aria-describedby={!canRestore ? "recovery-unavailable" : undefined}
          onClick={() => void onRestore().catch(() => undefined)}
        >
          <ShieldCheck aria-hidden="true" />
          <span>
            <strong>Recovery &amp; safety</strong>
            <small>Default 15s · <span>Reset now</span></small>
          </span>
        </Button>
        {!canRestore ? <p id="recovery-unavailable" className="sr-only">Physical desktop restoration is unavailable on this backend.</p> : null}
      </SidebarFooter>
    </Sidebar>
  );
}
