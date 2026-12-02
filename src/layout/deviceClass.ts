export type DeviceFormFactor = 'phone' | 'tablet';

export interface ViewportProfile {
  width: number;
  height: number;
  aspectRatio: number;
  formFactor: DeviceFormFactor;
  isLandscape: boolean;
}

const TABLET_MIN_SHORT_EDGE_DP = 600;

export function classifyViewport(width: number, height: number): ViewportProfile {
  const safeWidth = Math.max(width, 1);
  const safeHeight = Math.max(height, 1);
  const shortEdge = Math.min(safeWidth, safeHeight);
  const longEdge = Math.max(safeWidth, safeHeight);

  return {
    width: safeWidth,
    height: safeHeight,
    aspectRatio: Number((longEdge / shortEdge).toFixed(2)),
    formFactor: shortEdge >= TABLET_MIN_SHORT_EDGE_DP ? 'tablet' : 'phone',
    isLandscape: safeWidth >= safeHeight,
  };
}
