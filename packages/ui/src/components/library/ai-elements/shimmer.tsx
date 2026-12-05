"use client";

import type { MotionProps } from "motion/react";
import type { ComponentType, CSSProperties, ElementType, ReactNode } from "react";

import { cn } from "@/lib/utils";
import { motion } from "motion/react";
import { createElement, memo, useMemo } from "react";

type MotionHTMLProps = MotionProps & Record<string, unknown>;

// Cache motion components at module level so each element type maps to one
// stable component identity across renders (supports tags and components).
const motionComponentCache = new Map<ElementType, ComponentType<MotionHTMLProps>>();

const getMotionComponent = (element: ElementType) => {
  let component = motionComponentCache.get(element);
  if (!component) {
    component = motion.create(
      element as Parameters<typeof motion.create>[0]
    ) as ComponentType<MotionHTMLProps>;
    motionComponentCache.set(element, component);
  }
  return component;
};

/** Renders `as` through its cached motion component. */
const MotionElement = ({
  as,
  children,
  ...props
}: MotionHTMLProps & { as: ElementType; children?: ReactNode }) =>
  createElement(getMotionComponent(as), props, children);

export interface TextShimmerProps {
  children: string;
  as?: ElementType;
  className?: string;
  duration?: number;
  spread?: number;
}

const ShimmerComponent = ({
  children,
  as: Component = "p",
  className,
  duration = 2,
  spread = 2,
}: TextShimmerProps) => {
  const dynamicSpread = useMemo(
    () => (children?.length ?? 0) * spread,
    [children, spread]
  );

  return (
    <MotionElement
      as={Component}
      animate={{ backgroundPosition: "0% center" }}
      className={cn(
        "relative inline-block bg-[length:250%_100%,auto] bg-clip-text text-transparent",
        "[--bg:linear-gradient(90deg,#0000_calc(50%-var(--spread)),var(--color-background),#0000_calc(50%+var(--spread)))] [background-repeat:no-repeat,padding-box]",
        className
      )}
      initial={{ backgroundPosition: "100% center" }}
      style={
        {
          "--spread": `${dynamicSpread}px`,
          backgroundImage:
            "var(--bg), linear-gradient(var(--color-muted-foreground), var(--color-muted-foreground))",
        } as CSSProperties
      }
      transition={{
        duration,
        ease: "linear",
        repeat: Number.POSITIVE_INFINITY,
      }}
    >
      {children}
    </MotionElement>
  );
};

export const Shimmer = memo(ShimmerComponent);
