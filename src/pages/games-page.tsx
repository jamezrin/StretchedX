import { Gamepad2, Plus } from "lucide-react";

import { ProfileEditor } from "@/components/profile-editor";
import { Button } from "@/components/ui/button";
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty";
import { Skeleton } from "@/components/ui/skeleton";
import type { AppStatus, Display, GameProfile, Program } from "@/lib/tauri";
import type { EditableDisplaySettings } from "@/lib/profile-math";

type GamesPageProps = {
  loading: boolean;
  profiles: GameProfile[];
  selectedProfile: GameProfile | null;
  selectedDraft: GameProfile | null;
  displays: Display[];
  status: AppStatus | null;
  onAddGame: (() => void) | null;
  onSave: (profile: GameProfile) => Promise<void>;
  onDraftChange: (profile: GameProfile) => void;
  onDelete: (profileId: string) => Promise<void>;
  onApply: (profileId: string) => Promise<void>;
  onTest: (profileId: string) => Promise<void>;
  onGamescopeLaunchOptions: (settings: EditableDisplaySettings) => Promise<string>;
  onLaunchSteamGame: (appId: number) => Promise<void>;
  onBrowseForProgram: (profile: GameProfile) => Promise<Program | null>;
};

export function GamesPage({
  loading,
  profiles,
  selectedProfile,
  selectedDraft,
  displays,
  status,
  onAddGame,
  onSave,
  onDraftChange,
  onDelete,
  onApply,
  onTest,
  onGamescopeLaunchOptions,
  onLaunchSteamGame,
  onBrowseForProgram,
}: GamesPageProps) {
  if (loading) {
    return (
      <div className="page-loading" aria-label="Loading profiles">
        <Skeleton className="h-12 w-1/3" />
        <Skeleton className="h-5 w-1/2" />
        <Skeleton className="h-px w-full" />
        <Skeleton className="h-72 w-full" />
      </div>
    );
  }

  if (!status) {
    return (
      <Empty>
        <EmptyHeader>
          <EmptyMedia variant="icon"><Gamepad2 /></EmptyMedia>
          <EmptyTitle>Backend unavailable</EmptyTitle>
          <EmptyDescription>
            Review the load error above, then try loading Stretched X again.
          </EmptyDescription>
        </EmptyHeader>
      </Empty>
    );
  }

  if (profiles.length === 0 || !selectedProfile || !selectedDraft) {
    return (
      <Empty>
        <EmptyHeader>
          <EmptyMedia variant="icon"><Gamepad2 /></EmptyMedia>
          <EmptyTitle role="heading" aria-level={1}>No games yet</EmptyTitle>
          <EmptyDescription>
            {status.capabilities.physicalSwitching
              ? "Add a game from any launcher. Stretched X changes your screen when it starts and puts it back when it closes."
              : "Add a Steam game to choose its shape and get the launch options for it."}
          </EmptyDescription>
        </EmptyHeader>
        <EmptyContent>
          <Button disabled={onAddGame === null} onClick={() => onAddGame?.()}>
            <Plus data-icon="inline-start" />
            Add game
          </Button>
        </EmptyContent>
      </Empty>
    );
  }

  return (
    <ProfileEditor
      key={selectedProfile.id}
      profile={selectedProfile}
      draft={selectedDraft}
      displays={displays}
      status={status}
      onSave={onSave}
      onDraftChange={onDraftChange}
      onDelete={onDelete}
      onApply={onApply}
      onTest={onTest}
      onGamescopeLaunchOptions={onGamescopeLaunchOptions}
      onLaunchSteamGame={onLaunchSteamGame}
      onBrowseForProgram={onBrowseForProgram}
    />
  );
}
