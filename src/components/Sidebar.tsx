import {
  ArrowUpFromLine,
  ArrowDownToLine,
  Activity,
  Users,
  Settings,
  Shield,
  HelpCircle,
} from "lucide-react";
import type { IdentityInfo } from "../types";

export type NavTab = "send" | "receive" | "transfers" | "friends" | "settings";

interface SidebarProps {
  activeTab: NavTab;
  onSelectTab: (tab: NavTab) => void;
  activeTransfersCount: number;
  incomingOffersCount: number;
  incomingFriendRequestsCount: number;
  identity: IdentityInfo | null;
  appVersion: string;
  onOpenOnboarding: () => void;
}

export function Sidebar({
  activeTab,
  onSelectTab,
  activeTransfersCount,
  incomingOffersCount,
  incomingFriendRequestsCount,
  identity,
  appVersion,
  onOpenOnboarding,
}: SidebarProps) {
  const items: {
    id: NavTab;
    label: string;
    icon: typeof ArrowUpFromLine;
    badge?: number;
    badgeHighlight?: boolean;
  }[] = [
    { id: "send", label: "Envoyer", icon: ArrowUpFromLine },
    {
      id: "receive",
      label: "Recevoir",
      icon: ArrowDownToLine,
      badge: incomingOffersCount > 0 ? incomingOffersCount : undefined,
      badgeHighlight: incomingOffersCount > 0,
    },
    {
      id: "transfers",
      label: "Transferts",
      icon: Activity,
      badge: activeTransfersCount > 0 ? activeTransfersCount : undefined,
    },
    {
      id: "friends",
      label: "Amis",
      icon: Users,
      badge: incomingFriendRequestsCount > 0 ? incomingFriendRequestsCount : undefined,
      badgeHighlight: incomingFriendRequestsCount > 0,
    },
    { id: "settings", label: "Paramètres", icon: Settings },
  ];

  return (
    <aside className="w-[216px] shrink-0 bg-[#0f1011] border-r border-[#23252a] flex flex-col justify-between p-3">
      <nav aria-label="Navigation principale" className="space-y-1">
        {items.map((item) => {
          const Icon = item.icon;
          const active = activeTab === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => onSelectTab(item.id)}
              className={`w-full flex items-center justify-between px-2.5 py-2 rounded-lg text-[13px] font-medium cursor-pointer ${
                active
                  ? "bg-[#18191a] text-[#f7f8f8] border border-[#34343a]"
                  : "text-[#8a8f98] hover:text-[#f7f8f8] hover:bg-[#141516] border border-transparent"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <Icon
                  className={`w-4 h-4 ${active ? "text-[#828fff]" : "text-[#8a8f98]"}`}
                />
                <span>{item.label}</span>
              </span>
              {item.badge !== undefined && (
                <span
                  className={`px-1.5 py-0.5 rounded-full text-[11px] font-mono-tabular leading-none ${
                    item.badgeHighlight
                      ? "bg-[#5e6ad2] text-white"
                      : "bg-[#191a1b] text-[#d0d6e0] border border-[#23252a]"
                  }`}
                >
                  {item.badge}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      <div className="space-y-2">
        <button
          type="button"
          onClick={onOpenOnboarding}
          className="w-full flex items-center gap-2 px-2.5 py-1.5 rounded-lg text-[12px] font-medium text-[#8a8f98] hover:text-[#f7f8f8] hover:bg-[#141516] border border-transparent cursor-pointer"
        >
          <HelpCircle className="w-3.5 h-3.5 text-[#828fff]" />
          <span>Guide rapide</span>
        </button>

        <div className="rounded-lg bg-[#141516] border border-[#23252a] p-2.5 space-y-1">
          <div className="flex items-center justify-between gap-1.5 text-[11px] font-medium text-[#8a8f98]">
            <span className="inline-flex items-center gap-1.5">
              <Shield className="w-3.5 h-3.5 text-[#5e6ad2]" />
              <span>Mon nœud P2P</span>
            </span>
            {appVersion && (
              <span className="font-mono-tabular text-[10px] text-[#62666d]">
                v{appVersion}
              </span>
            )}
          </div>
          <div className="text-[13px] font-medium text-[#f7f8f8] truncate">
            {identity?.display_name ?? "Chargement…"}
          </div>
          <div className="text-[11px] font-mono-tabular text-[#62666d] truncate">
            {identity?.fingerprint ?? "----"}
          </div>
        </div>
      </div>
    </aside>
  );
}
