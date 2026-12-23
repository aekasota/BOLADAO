import { forwardRef } from "react";
import * as Lucide from "lucide-react";
import type { LucideIcon, LucideProps } from "lucide-react";
import { useDrawings } from "../theme/nostalgia/active";

/** A Lucide icon that becomes its own drawing while the Nostalgia theme is on. */
function themed(name: string, Line: LucideIcon): LucideIcon {
  const Icon = forwardRef<SVGSVGElement, LucideProps>(function Icon(props, ref) {
    const drawing = useDrawings()?.[name];
    if (!drawing) return <Line ref={ref} {...props} />;
    const { size = 24, color, strokeWidth: _w, absoluteStrokeWidth: _a, className, style, children: _c, ...rest } = props;
    // Drawings carry shading, so they need a little more room than a line icon; glyphs do not.
    const px = drawing.glyph ? Number(size) : Math.max(14, Math.round(Number(size) * 1.28));
    return (
      <svg
        ref={ref}
        xmlns="http://www.w3.org/2000/svg"
        aria-hidden={rest["aria-label"] || rest.role ? undefined : true}
        {...rest}
        width={px}
        height={px}
        viewBox={drawing.glyph ? "0 0 16 16" : "0 0 32 32"}
        className={"nos-icon" + (drawing.glyph ? " nos-glyph" : "") + (className ? " " + className : "")}
        style={{ flexShrink: 0, color, ...style }}
        dangerouslySetInnerHTML={{ __html: px <= 20 && drawing.small ? drawing.small : drawing.svg }}
      />
    );
  });
  Icon.displayName = name;
  return Icon;
}

export const Activity = /*#__PURE__*/ themed("Activity", Lucide.Activity);
export const AlertCircle = /*#__PURE__*/ themed("AlertCircle", Lucide.AlertCircle);
export const Archive = /*#__PURE__*/ themed("Archive", Lucide.Archive);
export const ArrowDown = /*#__PURE__*/ themed("ArrowDown", Lucide.ArrowDown);
export const ArrowDownToLine = /*#__PURE__*/ themed("ArrowDownToLine", Lucide.ArrowDownToLine);
export const ArrowLeft = /*#__PURE__*/ themed("ArrowLeft", Lucide.ArrowLeft);
export const ArrowLeftToLine = /*#__PURE__*/ themed("ArrowLeftToLine", Lucide.ArrowLeftToLine);
export const ArrowRightToLine = /*#__PURE__*/ themed("ArrowRightToLine", Lucide.ArrowRightToLine);
export const ArrowUp = /*#__PURE__*/ themed("ArrowUp", Lucide.ArrowUp);
export const Bell = /*#__PURE__*/ themed("Bell", Lucide.Bell);
export const CalendarDays = /*#__PURE__*/ themed("CalendarDays", Lucide.CalendarDays);
export const Check = /*#__PURE__*/ themed("Check", Lucide.Check);
export const CheckCheck = /*#__PURE__*/ themed("CheckCheck", Lucide.CheckCheck);
export const ChevronDown = /*#__PURE__*/ themed("ChevronDown", Lucide.ChevronDown);
export const ChevronLeft = /*#__PURE__*/ themed("ChevronLeft", Lucide.ChevronLeft);
export const ChevronRight = /*#__PURE__*/ themed("ChevronRight", Lucide.ChevronRight);
export const CircleHelp = /*#__PURE__*/ themed("CircleHelp", Lucide.CircleHelp);
export const ClipboardPaste = /*#__PURE__*/ themed("ClipboardPaste", Lucide.ClipboardPaste);
export const Clock = /*#__PURE__*/ themed("Clock", Lucide.Clock);
export const Clock3 = /*#__PURE__*/ themed("Clock3", Lucide.Clock3);
export const Command = /*#__PURE__*/ themed("Command", Lucide.Command);
export const Copy = /*#__PURE__*/ themed("Copy", Lucide.Copy);
export const CopyCheck = /*#__PURE__*/ themed("CopyCheck", Lucide.CopyCheck);
export const Cpu = /*#__PURE__*/ themed("Cpu", Lucide.Cpu);
export const Download = /*#__PURE__*/ themed("Download", Lucide.Download);
export const ExternalLink = /*#__PURE__*/ themed("ExternalLink", Lucide.ExternalLink);
export const File = /*#__PURE__*/ themed("File", Lucide.File);
export const FileAudio = /*#__PURE__*/ themed("FileAudio", Lucide.FileAudio);
export const FileAudio2 = /*#__PURE__*/ themed("FileAudio2", Lucide.FileAudio2);
export const FileImage = /*#__PURE__*/ themed("FileImage", Lucide.FileImage);
export const FileUp = /*#__PURE__*/ themed("FileUp", Lucide.FileUp);
export const FileVideo = /*#__PURE__*/ themed("FileVideo", Lucide.FileVideo);
export const FileVideo2 = /*#__PURE__*/ themed("FileVideo2", Lucide.FileVideo2);
export const Files = /*#__PURE__*/ themed("Files", Lucide.Files);
export const Film = /*#__PURE__*/ themed("Film", Lucide.Film);
export const FolderOpen = /*#__PURE__*/ themed("FolderOpen", Lucide.FolderOpen);
export const Gamepad2 = /*#__PURE__*/ themed("Gamepad2", Lucide.Gamepad2);
export const Gauge = /*#__PURE__*/ themed("Gauge", Lucide.Gauge);
export const Globe = /*#__PURE__*/ themed("Globe", Lucide.Globe);
export const GripVertical = /*#__PURE__*/ themed("GripVertical", Lucide.GripVertical);
export const HardDrive = /*#__PURE__*/ themed("HardDrive", Lucide.HardDrive);
export const ImagePlus = /*#__PURE__*/ themed("ImagePlus", Lucide.ImagePlus);
export const Inbox = /*#__PURE__*/ themed("Inbox", Lucide.Inbox);
export const Info = /*#__PURE__*/ themed("Info", Lucide.Info);
export const KeyRound = /*#__PURE__*/ themed("KeyRound", Lucide.KeyRound);
export const Languages = /*#__PURE__*/ themed("Languages", Lucide.Languages);
export const Library = /*#__PURE__*/ themed("Library", Lucide.Library);
export const Link = /*#__PURE__*/ themed("Link", Lucide.Link);
export const ListMusic = /*#__PURE__*/ themed("ListMusic", Lucide.ListMusic);
export const ListPlus = /*#__PURE__*/ themed("ListPlus", Lucide.ListPlus);
export const ListX = /*#__PURE__*/ themed("ListX", Lucide.ListX);
export const LoaderCircle = /*#__PURE__*/ themed("LoaderCircle", Lucide.LoaderCircle);
export const Maximize2 = /*#__PURE__*/ themed("Maximize2", Lucide.Maximize2);
export const Minimize2 = /*#__PURE__*/ themed("Minimize2", Lucide.Minimize2);
export const Minus = /*#__PURE__*/ themed("Minus", Lucide.Minus);
export const Monitor = /*#__PURE__*/ themed("Monitor", Lucide.Monitor);
export const MoreHorizontal = /*#__PURE__*/ themed("MoreHorizontal", Lucide.MoreHorizontal);
export const Music = /*#__PURE__*/ themed("Music", Lucide.Music);
export const Music2 = /*#__PURE__*/ themed("Music2", Lucide.Music2);
export const Network = /*#__PURE__*/ themed("Network", Lucide.Network);
export const Palette = /*#__PURE__*/ themed("Palette", Lucide.Palette);
export const Paperclip = /*#__PURE__*/ themed("Paperclip", Lucide.Paperclip);
export const Pause = /*#__PURE__*/ themed("Pause", Lucide.Pause);
export const PenLine = /*#__PURE__*/ themed("PenLine", Lucide.PenLine);
export const Pencil = /*#__PURE__*/ themed("Pencil", Lucide.Pencil);
export const Play = /*#__PURE__*/ themed("Play", Lucide.Play);
export const Plus = /*#__PURE__*/ themed("Plus", Lucide.Plus);
export const Redo2 = /*#__PURE__*/ themed("Redo2", Lucide.Redo2);
export const RefreshCw = /*#__PURE__*/ themed("RefreshCw", Lucide.RefreshCw);
export const Repeat = /*#__PURE__*/ themed("Repeat", Lucide.Repeat);
export const RotateCcw = /*#__PURE__*/ themed("RotateCcw", Lucide.RotateCcw);
export const RotateCw = /*#__PURE__*/ themed("RotateCw", Lucide.RotateCw);
export const Rss = /*#__PURE__*/ themed("Rss", Lucide.Rss);
export const Scissors = /*#__PURE__*/ themed("Scissors", Lucide.Scissors);
export const Search = /*#__PURE__*/ themed("Search", Lucide.Search);
export const Send = /*#__PURE__*/ themed("Send", Lucide.Send);
export const Settings = /*#__PURE__*/ themed("Settings", Lucide.Settings);
export const SkipBack = /*#__PURE__*/ themed("SkipBack", Lucide.SkipBack);
export const SkipForward = /*#__PURE__*/ themed("SkipForward", Lucide.SkipForward);
export const Sliders = /*#__PURE__*/ themed("Sliders", Lucide.Sliders);
export const SlidersHorizontal = /*#__PURE__*/ themed("SlidersHorizontal", Lucide.SlidersHorizontal);
export const Smartphone = /*#__PURE__*/ themed("Smartphone", Lucide.Smartphone);
export const Sparkles = /*#__PURE__*/ themed("Sparkles", Lucide.Sparkles);
export const Square = /*#__PURE__*/ themed("Square", Lucide.Square);
export const Star = /*#__PURE__*/ themed("Star", Lucide.Star);
export const Terminal = /*#__PURE__*/ themed("Terminal", Lucide.Terminal);
export const Trash2 = /*#__PURE__*/ themed("Trash2", Lucide.Trash2);
export const Undo2 = /*#__PURE__*/ themed("Undo2", Lucide.Undo2);
export const Unplug = /*#__PURE__*/ themed("Unplug", Lucide.Unplug);
export const Volume2 = /*#__PURE__*/ themed("Volume2", Lucide.Volume2);
export const VolumeX = /*#__PURE__*/ themed("VolumeX", Lucide.VolumeX);
export const Wrench = /*#__PURE__*/ themed("Wrench", Lucide.Wrench);
export const X = /*#__PURE__*/ themed("X", Lucide.X);
