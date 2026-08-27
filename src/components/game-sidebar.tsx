import {
  Compass,
  Gamepad2,
  Monitor,
  Settings,
  ShieldCheck,
} from "lucide-react";

import { Separator } from "@/components/ui/separator";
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

export type AppPage = "games" | "discover" | "displays" | "settings";

type GameSidebarProps = {
  page: AppPage;
  profiles: GameProfile[];
  selectedProfileId: string | null;
  onPageChange: (page: AppPage) => void;
  onProfileChange: (profileId: string) => void;
  onRestore: () => Promise<void>;
};

const navigation = [
  { page: "games" as const, label: "Games", icon: Gamepad2 },
  { page: "discover" as const, label: "Discover", icon: Compass },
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
  onRestore,
}: GameSidebarProps) {
  return (
    <Sidebar collapsible="none" className="app-sidebar">
      <SidebarHeader>
        <button
          className="brand"
          type="button"
          onClick={() => onPageChange("games")}
          aria-label="GameResX home"
        >
          GameRes<span>X</span>
        </button>
      </SidebarHeader>
      <SidebarContent>
        <SidebarGroup>
          <SidebarGroupContent>
            <SidebarMenu className="primary-navigation" aria-label="Primary navigation">
              {navigation.map(({ page: destination, label, icon: Icon }) => (
                <SidebarMenuItem key={destination}>
                  <SidebarMenuButton
                    type="button"
                    isActive={page === destination}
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
        <Separator />
        <SidebarGroup className="games-group">
          <SidebarGroupLabel>GAMES</SidebarGroupLabel>
          <SidebarGroupContent>
            <SidebarMenu aria-label="Game profiles">
              {profiles.map((profile, index) => (
                <SidebarMenuItem key={profile.id}>
                  <SidebarMenuButton
                    type="button"
                    isActive={page === "games" && selectedProfileId === profile.id}
                    onClick={() => {
                      onProfileChange(profile.id);
                      onPageChange("games");
                    }}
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
      </SidebarContent>
      <SidebarFooter>
        <Separator />
        <button className="recovery-control" type="button" onClick={() => void onRestore()}>
          <ShieldCheck aria-hidden="true" />
          <span>
            <strong>Recovery &amp; safety</strong>
            <small>Default 10s · <span>Reset now</span></small>
          </span>
        </button>
      </SidebarFooter>
    </Sidebar>
  );
}
