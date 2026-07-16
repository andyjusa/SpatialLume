import type { Metadata } from "next";
import { RgbConsole } from "./rgb-console";

export const metadata: Metadata = {
  title: "SpatialLume · Spatial RGB Studio",
  description: "PC RGB, LCD와 펌프를 하나의 3D 모델에서 제어하는 로컬 Rust 콘솔",
};

export default function Home() {
  return <RgbConsole />;
}
