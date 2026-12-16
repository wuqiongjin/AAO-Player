import { Stack } from 'expo-router';
import { StatusBar } from 'expo-status-bar';
import { SafeAreaProvider } from 'react-native-safe-area-context';

export default function RootLayout() {
  return (
    <SafeAreaProvider>
      <StatusBar style="light" hidden />
      <Stack
        screenOptions={{
          headerShown: false,
          contentStyle: { backgroundColor: '#0B1020' },
          // Keep status bar hidden across every route and disable home-indicator auto-hide so
          // iOS uses edge-gesture deferral (dimmed bar, edge-swipe only) instead of waking on every tap.
          statusBarHidden: true,
          autoHideHomeIndicator: false,
        }}
      >
        <Stack.Screen name="play" options={{ gestureEnabled: false }} />
      </Stack>
    </SafeAreaProvider>
  );
}
