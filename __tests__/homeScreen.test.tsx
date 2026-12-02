import { render, screen } from '@testing-library/react-native';
import { getEngineVersion } from 'aao-engine-bridge';
import HomeScreen from '../app/index';

jest.mock('aao-engine-bridge', () => ({
  getEngineVersion: jest.fn(),
}));

const mockedGetEngineVersion = jest.mocked(getEngineVersion);

describe('HomeScreen', () => {
  beforeEach(() => {
    mockedGetEngineVersion.mockReset();
  });

  it('displays the Rust FFI version string returned by aao-engine-bridge', async () => {
    mockedGetEngineVersion.mockReturnValue('aao-engine 0.1.0');

    await render(<HomeScreen />);

    expect(screen.getByText('AAO Player')).toBeTruthy();
    expect(screen.getByTestId('engine-version').props.children).toBe('aao-engine 0.1.0');
  });

  it('shows a diagnostic fallback when the native bridge is unavailable', async () => {
    mockedGetEngineVersion.mockImplementation(() => {
      throw new Error('Native module not linked');
    });

    await render(<HomeScreen />);

    expect(screen.getByTestId('engine-version').props.children).toBe('unavailable');
    expect(screen.getByTestId('engine-error').props.children).toBe('Native module not linked');
  });
});
