import { classifyViewport } from '@/layout/deviceClass';

describe('classifyViewport', () => {
  it('classifies a 20:9 landscape phone', () => {
    const profile = classifyViewport(915, 412);
    expect(profile.formFactor).toBe('phone');
    expect(profile.isLandscape).toBe(true);
    expect(profile.aspectRatio).toBe(2.22);
  });

  it('classifies a 4:3 iPad in landscape', () => {
    const profile = classifyViewport(1024, 768);
    expect(profile.formFactor).toBe('tablet');
    expect(profile.isLandscape).toBe(true);
    expect(profile.aspectRatio).toBe(1.33);
  });

  it('classifies a 3:2 tablet in landscape', () => {
    const profile = classifyViewport(1200, 800);
    expect(profile.formFactor).toBe('tablet');
    expect(profile.isLandscape).toBe(true);
    expect(profile.aspectRatio).toBe(1.5);
  });
});
