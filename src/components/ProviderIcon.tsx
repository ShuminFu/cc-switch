import React, { memo, useEffect, useMemo, useState } from "react";
import {
  getLoadedIconIndex,
  hasIcon,
  isUrlIcon,
  loadIconIndex,
} from "@/icons/extracted/lazy";
import { getIconMetadata } from "@/icons/extracted/metadata";
import { cn } from "@/lib/utils";

interface ProviderIconProps {
  icon?: string; // 图标名称
  name: string; // 供应商名称（用于 fallback）
  color?: string; // 自定义颜色 (Deprecated, kept for compatibility but ignored for SVG)
  size?: number | string; // 尺寸
  className?: string;
  showFallback?: boolean; // 是否显示 fallback
}

const ProviderIconImpl: React.FC<ProviderIconProps> = ({
  icon,
  name,
  color,
  size = 32,
  className,
  showFallback = true,
}) => {
  // PERF-12: the SVG strings / asset URLs live in a lazily loaded chunk;
  // existence is known up front, so no fallback flashes while it loads.
  const knownIcon = !!icon && hasIcon(icon);
  const [iconIndex, setIconIndex] = useState(getLoadedIconIndex);
  useEffect(() => {
    if (!knownIcon || iconIndex) return;
    let active = true;
    void loadIconIndex().then((mod) => {
      if (active) setIconIndex(mod);
    });
    return () => {
      active = false;
    };
  }, [knownIcon, iconIndex]);

  // 获取内联 SVG 字符串
  const iconSvg = useMemo(() => {
    if (icon && iconIndex && !isUrlIcon(icon) && hasIcon(icon)) {
      return iconIndex.getIcon(icon);
    }
    return "";
  }, [icon, iconIndex]);
  // React compares dangerouslySetInnerHTML by object identity: a fresh
  // { __html } on every render re-parses the SVG into the DOM on every commit
  // (dozens of icons per re-render in the provider forms' preset list).
  const iconHtml = useMemo(() => ({ __html: iconSvg }), [iconSvg]);

  // 获取图标 URL（URL_ICONS 列表中的 SVG / 光栅图片）
  const iconUrl = useMemo(() => {
    if (icon && iconIndex && isUrlIcon(icon)) {
      return iconIndex.getIconUrl(icon);
    }
    return "";
  }, [icon, iconIndex]);

  // 计算尺寸样式
  const sizeStyle = useMemo(() => {
    const sizeValue = typeof size === "number" ? `${size}px` : size;
    return {
      width: sizeValue,
      height: sizeValue,
      fontSize: sizeValue,
      lineHeight: 1,
    };
  }, [size]);

  // 获取有效颜色：优先使用传入的有效 color，否则从元数据获取 defaultColor
  const effectiveColor = useMemo(() => {
    if (color && typeof color === "string" && color.trim() !== "") {
      return color;
    }
    if (icon) {
      const metadata = getIconMetadata(icon);
      if (metadata?.defaultColor && metadata.defaultColor !== "currentColor") {
        return metadata.defaultColor;
      }
    }
    return undefined;
  }, [color, icon]);

  // 内联 SVG 渲染（支持 CSS currentColor 着色）
  if (iconSvg) {
    return (
      <span
        className={cn(
          "inline-flex items-center justify-center shrink-0",
          className,
        )}
        title={name}
        style={{ ...sizeStyle, color: effectiveColor }}
        dangerouslySetInnerHTML={iconHtml}
      />
    );
  }

  // URL-based 图标（大型 SVG / 光栅图片）：以 <img> 渲染
  if (iconUrl) {
    return (
      <img
        src={iconUrl}
        alt={name}
        title={name}
        className={cn(
          "inline-flex items-center justify-center shrink-0 object-contain",
          className,
        )}
        style={{ width: sizeStyle.width, height: sizeStyle.height }}
        loading="lazy"
      />
    );
  }

  // Known icon still loading: keep its box, no initials flash
  if (knownIcon) {
    return (
      <span
        className={cn("inline-flex shrink-0", className)}
        title={name}
        style={sizeStyle}
        aria-hidden="true"
        data-icon-loading=""
      />
    );
  }

  // Fallback：显示首字母
  if (showFallback) {
    const initials = name
      .split(" ")
      .map((word) => word[0])
      .join("")
      .toUpperCase()
      .slice(0, 2);
    const fallbackFontSize =
      typeof size === "number" ? `${Math.max(size * 0.5, 12)}px` : "0.5em";
    return (
      <span
        className={cn(
          "inline-flex items-center justify-center shrink-0 rounded-lg",
          "bg-muted text-muted-foreground font-semibold",
          className,
        )}
        title={name}
        style={sizeStyle}
      >
        <span
          style={{
            fontSize: fallbackFontSize,
          }}
        >
          {initials}
        </span>
      </span>
    );
  }

  return null;
};

// Props are primitives; skip re-rendering when a parent re-renders.
export const ProviderIcon = memo(ProviderIconImpl);
